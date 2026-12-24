//! Comandos IPC do SSH (Fase 2, ADR-0003). Só traduz IPC ⇄ core/store.
//!
//! Fluxo da conexão rápida:
//! 1. `ssh_prepare(endereço)` → a UI sabe se precisa pedir login (e com qual usuário
//!    pré-preenchido). A senha **nunca** volta: só `hasPassword`.
//! 2. `session_open_ssh` conecta. Chave nova → evento `hostKeyPrompt` no `onEvent`; a UI
//!    responde com `ssh_host_key_answer(promptId, aceitar)`. Quando a conexão termina (sucesso,
//!    erro ou prazo), a pergunta pendente é fechada (`hostKeyPromptClosed`).
//! 3. Login digitado só é salvo **depois** de autenticar (senha errada nunca vai para o cofre).
//! 4. Nome detectado no prompt → gravado no host (nunca sobre description manual) e evento
//!    `nameDetected`. Prompt genérico em host sem nome → `nameNeeded`; nome do prompt mudou e o
//!    salvo foi digitado → `nameDiffers`.
//!
//! Regras do threat model: a UI nunca diz qual chave confiar (o backend usa a da negociação);
//! sem reconexão automática; senha em `Zeroizing` desde a entrada; nada disso vai para log.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rumvex_core::session::{SessionId, SessionManager};
use rumvex_core::transport::TransportEvent;
use rumvex_core::transport::ssh::tofu::{
    DECISION_TIMEOUT, HostKeyPrompt, KnownHosts, KnownHostsError, KnownKey, PendingPrompts,
    PromptId, TofuVerifier,
};
use rumvex_core::transport::ssh::{
    HostKey, SshAuth, SshConnectError, SshOptions, SshTransport, check_private_key,
};
use rumvex_store::{
    Credential, Host, HostKeyCheck, Id, KnownHost, Protocol, SecretString, Store, check_username,
};
use serde::{Deserialize, Deserializer, Serialize};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{State, Webview};
use tokio::sync::mpsc::Receiver;
use zeroize::Zeroizing;

use super::error::{CommandError, ErrorKind};
use super::history::{HistoryHub, HistoryStatusInfo};
use super::hosts::CredentialInfo;
use super::key_file::{key_path, read_key};
use super::remote::{NameEvent, open_session, session_sink, validate_address, validate_port};
use super::session::{ChannelSink, ExitInfo, validate_size};
use crate::state::{ConnectSlots, PageGenerations, StoreState, blocking};

/// Mesmo limite do store (validado aqui também para não mandar lixo ao servidor).
const MAX_PASSWORD: usize = 1024;
const DEFAULT_PORT: u16 = 22;

/// Senha vinda da UI: vai direto para `Zeroizing` (zerada ao sair de uso). `Debug` = `***`.
/// Não implementa `Serialize`: não tem como voltar para a UI.
pub struct Password(Zeroizing<String>);

impl<'de> Deserialize<'de> for Password {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d).map(|s| Self(Zeroizing::new(s)))
    }
}

impl Password {
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

/// Login digitado no diálogo.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LoginInput {
    pub username: String,
    /// Senha do login ou, com `key_path`, a senha da chave (vazia = chave sem senha).
    pub password: Password,
    /// Salvar a senha no cofre do sistema (vale para a credencial compartilhada).
    pub save: bool,
    /// Entrar com a chave privada deste arquivo. O backend lê; o conteúdo nunca passa pela UI.
    #[serde(default)]
    pub key_path: Option<String>,
}

/// Pedido de conexão.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenSshRequest {
    pub address: String,
    /// Padrão 22.
    pub port: Option<u16>,
    /// Ausente = usar a credencial salva do host (ou a escolhida em `credential_id`).
    pub login: Option<LoginInput>,
    /// Login salvo escolhido no diálogo: a senha vem do cofre (nunca da UI). Depois de
    /// autenticar, passa a ser o login do host. Não combina com `login`.
    #[serde(default)]
    pub credential_id: Option<Id>,
    /// Ausente = o que está salvo no host (padrão desligado). Informado = passa a valer para
    /// o host depois de conectar.
    pub legacy_algorithms: Option<bool>,
    /// "É outro equipamento": a host key mudou e o usuário confirmou que o IP passou para outro
    /// equipamento. A chave nova é **perguntada** (com a antiga ao lado) em vez de bloquear, e só
    /// troca se ele aceitar. Exige login digitado.
    #[serde(default)]
    pub replace_equipment: bool,
    pub cols: u16,
    pub rows: u16,
}

/// O que a UI precisa saber antes de conectar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SshPrepared {
    /// Endereço normalizado (igual ao salvo).
    pub address: String,
    pub port: u16,
    pub host_id: Option<Id>,
    pub description: Option<String>,
    pub credential: Option<CredentialInfo>,
    /// Sem senha salva nem chave: mostrar o diálogo de login.
    pub needs_login: bool,
    /// Usuário para pré-preencher o login (do host ou da última credencial usada).
    pub suggested_username: Option<String>,
    pub legacy_algorithms: bool,
}

/// Sessão SSH aberta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedSsh {
    pub session_id: SessionId,
    pub address: String,
    pub port: u16,
    pub host_id: Option<Id>,
    /// Description atual do host (o nome detectado depois chega por `nameDetected`).
    pub description: Option<String>,
    /// Conectou, mas não deu para salvar host/credencial (banco ou cofre com falha).
    pub save_failed: bool,
}

/// Eventos de uma conexão SSH, no `onEvent`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SshEvent {
    /// Chave nunca vista: mostrar e perguntar. Responder com `ssh_host_key_answer`.
    HostKeyPrompt {
        prompt_id: PromptId,
        address: String,
        port: u16,
        algorithm: String,
        fingerprint: String,
        /// Fingerprint da chave que será substituída ("É outro equipamento").
        previous_fingerprint: Option<String>,
    },
    /// A pergunta não vale mais (respondida, expirada ou conexão encerrada): fechar o diálogo.
    HostKeyPromptClosed { prompt_id: PromptId },
    /// O equipamento só aceita algoritmos legados (`kind` = o que não bateu: kex, cipher…).
    /// Perguntar se conecta com eles; a resposta usa `ssh_host_key_answer` com este id e o
    /// diálogo fecha com `hostKeyPromptClosed`. A senha fica no backend para a nova tentativa.
    /// `known` = este IP já tem host key registrada (já conectou com algoritmos modernos):
    /// pode ser interceptação, mostrar alerta forte.
    LegacyPrompt {
        prompt_id: PromptId,
        kind: String,
        known: bool,
    },
    /// Nome detectado no prompt e salvo como description do host.
    NameDetected { name: String },
    /// Prompt genérico (`Router#`) e host sem nome: oferecer um campo para o nome. `suggestion`
    /// = nome visto depois na mesma sessão; pode ser de outro equipamento (telnet/ssh a partir
    /// deste), então só vale se o usuário clicar.
    NameNeeded { suggestion: Option<String> },
    /// O prompt mudou e o nome salvo foi digitado. Responder com `host_resolve_name`.
    NameDiffers { saved: String, detected: String },
    /// Situação do histórico de sessão (sinal na aba).
    HistoryStatus { status: HistoryStatusInfo },
}

impl From<NameEvent> for SshEvent {
    fn from(event: NameEvent) -> Self {
        match event {
            NameEvent::Detected { name } => Self::NameDetected { name },
            NameEvent::Needed { suggestion } => Self::NameNeeded { suggestion },
            NameEvent::Differs { saved, detected } => Self::NameDiffers { saved, detected },
            NameEvent::History { status } => Self::HistoryStatus { status },
        }
    }
}

// ------------------------------------------------------------- validação

/// Login válido: usuário pela mesma regra do store (sem controle, invisíveis nem bidi),
/// senha não vazia (a da chave pode ser) e dentro do limite.
fn validate_login(login: &LoginInput) -> Result<(), CommandError> {
    check_username(&login.username).map_err(|_| CommandError::invalid("usuário"))?;
    let password = &login.password.0;
    let missing = password.is_empty() && login.key_path.is_none();
    if missing || password.len() > MAX_PASSWORD {
        return Err(CommandError::invalid("senha"));
    }
    Ok(())
}

// ------------------------------------------------------------ preparação

/// Lê o host e a credencial salvos. Falha do cofre ao checar a senha = "sem senha" (pede
/// login), para o acesso não depender do cofre funcionar.
pub(crate) fn prepare(
    store: &Store,
    address: &str,
    port: u16,
) -> Result<SshPrepared, CommandError> {
    let host = store.find_host(address, port, Protocol::Ssh)?;
    let credential = host
        .as_ref()
        .and_then(|h| h.credential_id)
        .map(|id| store.credential(id))
        .transpose()?;
    let credential = credential.map(|c| CredentialInfo::from_store(store, c));
    let can_login = credential
        .as_ref()
        .is_some_and(|c| c.has_password || c.key_path.is_some());
    let suggested_username = match &credential {
        Some(c) => Some(c.username.clone()),
        None => store.last_used_credential()?.map(|c| c.username),
    };
    Ok(SshPrepared {
        address: address.to_owned(),
        port,
        host_id: host.as_ref().map(|h| h.id),
        description: host.as_ref().and_then(|h| h.description.clone()),
        legacy_algorithms: host.as_ref().is_some_and(|h| h.legacy_algorithms),
        credential,
        needs_login: !can_login,
        suggested_username,
    })
}

/// Login digitado, para registrar depois de autenticar.
struct TypedLogin {
    password: Zeroizing<String>,
    save: bool,
    /// Entrou com a chave deste arquivo (`password` é a senha dela).
    key_path: Option<String>,
}

/// Com o que autenticar. Sem `Debug`: tem segredo.
#[derive(Clone)]
enum Secret {
    Password(Zeroizing<String>),
    Key {
        key: Zeroizing<String>,
        passphrase: Option<Zeroizing<String>>,
    },
}

impl Secret {
    fn auth(&self) -> SshAuth {
        match self.clone() {
            Self::Password(password) => SshAuth::Password(password),
            Self::Key { key, passphrase } => SshAuth::PrivateKey { key, passphrase },
        }
    }

    /// Chave que não abre (falta a senha dela) é erro aqui, antes de incomodar o equipamento.
    fn check(&self) -> Result<(), SshConnectError> {
        match self {
            Self::Password(_) => Ok(()),
            Self::Key { key, passphrase } => {
                check_private_key(key, passphrase.as_ref().map(|p| p.as_str()))
            }
        }
    }

    /// Senha ou chave salva na credencial. `None` = pedir login.
    fn saved(store: &Store, credential: &Credential) -> Result<Option<Self>, CommandError> {
        let copy = |s: SecretString| Zeroizing::new(s.expose().to_owned());
        // Cofre com falha = sem senha salva (não trava o acesso).
        if let Some(path) = &credential.key_path {
            return Ok(Some(Self::Key {
                key: read_key(&key_path(path)?)?,
                passphrase: store
                    .credential_key_passphrase(credential.id)
                    .ok()
                    .flatten()
                    .map(copy),
            }));
        }
        Ok(store
            .credential_password(credential.id)
            .ok()
            .flatten()
            .map(|s| Self::Password(copy(s))))
    }
}

/// Usuário, senha ou chave e opções para conectar.
struct Plan {
    username: String,
    secret: Secret,
    legacy_algorithms: bool,
    /// `Some` = login digitado (registrar depois de autenticar); `None` = senha salva.
    typed: Option<TypedLogin>,
    /// Credencial de onde veio a senha salva.
    saved_credential: Option<Id>,
    /// Login salvo escolhido no diálogo: vira o login do host depois de autenticar.
    chosen_credential: Option<Id>,
}

/// Decide com quem conectar: o login digitado ou a credencial salva do host.
fn plan(
    store: &Store,
    address: &str,
    port: u16,
    login: Option<LoginInput>,
    chosen: Option<Id>,
    legacy: Option<bool>,
) -> Result<Plan, CommandError> {
    let host = store.find_host(address, port, Protocol::Ssh)?;
    let legacy_algorithms =
        legacy.unwrap_or_else(|| host.as_ref().is_some_and(|h| h.legacy_algorithms));
    if let Some(login) = login {
        let (secret, path) = match &login.key_path {
            Some(typed) => {
                let path = key_path(typed)?;
                let secret = Secret::Key {
                    key: read_key(&path)?,
                    passphrase: (!login.password.0.is_empty()).then(|| login.password.0.clone()),
                };
                (secret, path.to_str().map(str::to_owned))
            }
            None => (Secret::Password(login.password.0.clone()), None),
        };
        let typed = TypedLogin {
            password: login.password.0,
            save: login.save,
            key_path: path,
        };
        return Ok(Plan {
            username: login.username.trim().to_owned(),
            secret,
            legacy_algorithms,
            typed: Some(typed),
            saved_credential: None,
            chosen_credential: None,
        });
    }
    let login_required = || CommandError::new(ErrorKind::LoginRequired, "informe usuário e senha");
    if let Some(id) = chosen {
        let credential = store.credential(id)?;
        let secret = Secret::saved(store, &credential)?.ok_or_else(|| {
            CommandError::new(
                ErrorKind::LoginRequired,
                "este login não tem senha salva; digite usuário e senha",
            )
        })?;
        return Ok(Plan {
            username: credential.username,
            secret,
            legacy_algorithms,
            typed: None,
            // Escolha explícita: não exige que o host já use esta credencial.
            saved_credential: None,
            chosen_credential: Some(id),
        });
    }
    let credential_id = host
        .and_then(|h| h.credential_id)
        .ok_or_else(login_required)?;
    let credential = store.credential(credential_id)?;
    let secret = Secret::saved(store, &credential)?.ok_or_else(login_required)?;
    Ok(Plan {
        username: credential.username,
        secret,
        legacy_algorithms,
        typed: None,
        saved_credential: Some(credential_id),
        chosen_credential: None,
    })
}

/// Depois de autenticar: garante o host, guarda o login digitado, a opção de legado e o
/// último acesso. Devolve o host atualizado.
fn remember(
    store: &Store,
    address: &str,
    port: u16,
    username: &str,
    typed: Option<TypedLogin>,
    chosen: Option<Id>,
    legacy: Option<bool>,
) -> Result<Host, CommandError> {
    let host = store.ensure_host(address, port, Protocol::Ssh)?;
    if let Some(login) = typed {
        match &login.key_path {
            Some(path) => {
                let passphrase =
                    (login.save && !login.password.is_empty()).then_some(login.password.as_str());
                store.remember_key_login(host.id, username, path, passphrase)?;
            }
            None => {
                store.remember_login(host.id, username, &login.password, login.save)?;
            }
        }
    }
    if let Some(id) = chosen
        && host.credential_id != Some(id)
    {
        store.set_host_credential(host.id, Some(id))?;
    }
    if let Some(enabled) = legacy
        && enabled != host.legacy_algorithms
    {
        store.set_host_legacy_algorithms(host.id, enabled)?;
    }
    store.mark_host_used(host.id)?;
    Ok(store.host(host.id)?)
}

// ------------------------------------------------------- host key (TOFU)

/// Registro de host keys no store. Qualquer diferença (tipo ou fingerprint) é `Changed`.
struct StoreKnownHosts {
    store: Arc<Store>,
    /// Credencial cuja senha **salva** será enviada. Se o host deixou de usá-la enquanto a
    /// conexão andava (chave esquecida ou equipamento trocado em outra aba), recusa.
    saved_credential: Option<Id>,
    /// "É outro equipamento" confirmado pelo usuário.
    replace: bool,
    /// Chave registrada que a aceita vai substituir (só com `replace`).
    previous: Previous,
}

/// Chave a substituir, anotada na checagem e mostrada na pergunta.
type Previous = Arc<Mutex<Option<KnownHost>>>;

fn lock_previous(previous: &Previous) -> MutexGuard<'_, Option<KnownHost>> {
    previous.lock().unwrap_or_else(PoisonError::into_inner)
}

impl StoreKnownHosts {
    fn ensure_credential(&self, host: &str, port: u16) -> Result<(), KnownHostsError> {
        let Some(expected) = self.saved_credential else {
            return Ok(());
        };
        match self.store.find_host(host, port, Protocol::Ssh) {
            Ok(Some(h)) if h.credential_id == Some(expected) => Ok(()),
            _ => Err(KnownHostsError),
        }
    }
}

impl KnownHosts for StoreKnownHosts {
    fn check(&self, host: &str, port: u16, key: &HostKey) -> Result<KnownKey, KnownHostsError> {
        self.ensure_credential(host, port)?;
        match self
            .store
            .check_host_key(host, port, &key.algorithm, &key.fingerprint)
        {
            Ok(HostKeyCheck::Trusted) => Ok(KnownKey::Trusted),
            Ok(HostKeyCheck::Unknown) => Ok(KnownKey::Unknown),
            // Troca confirmada: pergunta como chave nova. Sem aceite, nada muda no banco e a
            // próxima conexão volta a ser bloqueada.
            Ok(HostKeyCheck::Changed { known }) if self.replace => {
                *lock_previous(&self.previous) = Some(known);
                Ok(KnownKey::Unknown)
            }
            Ok(HostKeyCheck::Changed { .. }) => Ok(KnownKey::Changed),
            Err(_) => Err(KnownHostsError),
        }
    }

    fn trust(&self, host: &str, port: u16, key: &HostKey) -> Result<(), KnownHostsError> {
        self.ensure_credential(host, port)?;
        let previous = lock_previous(&self.previous).take();
        match previous {
            Some(previous) => {
                self.store
                    .replace_equipment(&previous, &key.algorithm, &key.fingerprint)
            }
            None => self
                .store
                .trust_host_key(host, port, &key.algorithm, &key.fingerprint),
        }
        .map_err(|_| KnownHostsError)
    }
}

/// Pergunta pela UI: evento `hostKeyPrompt` e espera `ssh_host_key_answer`.
struct ChannelPrompt {
    prompts: Arc<PendingPrompts>,
    owner: String,
    events: Channel<SshEvent>,
    previous: Previous,
}

/// Fecha o diálogo na UI quando a pergunta deixa de valer (inclusive se o futuro for
/// descartado no meio: prazo, erro ou fim da conexão).
struct CloseOnDrop<'a> {
    events: &'a Channel<SshEvent>,
    prompt_id: PromptId,
}

impl Drop for CloseOnDrop<'_> {
    fn drop(&mut self) {
        let _ = self.events.send(SshEvent::HostKeyPromptClosed {
            prompt_id: self.prompt_id,
        });
    }
}

impl HostKeyPrompt for ChannelPrompt {
    async fn ask(&self, host: &str, port: u16, key: &HostKey) -> bool {
        let Some(mut pending) = self.prompts.register(&self.owner) else {
            return false;
        };
        let prompt_id = pending.id();
        let _close = CloseOnDrop {
            events: &self.events,
            prompt_id,
        };
        let shown = self.events.send(SshEvent::HostKeyPrompt {
            prompt_id,
            address: host.to_owned(),
            port,
            algorithm: key.algorithm.clone(),
            fingerprint: key.fingerprint.clone(),
            previous_fingerprint: lock_previous(&self.previous)
                .as_ref()
                .map(|k| k.fingerprint.clone()),
        });
        if shown.is_err() {
            return false;
        }
        pending.wait().await
    }
}

// ---------------------------------------------------------------- conexão

/// Resultado de [`connect`]: a sessão aberta e o host salvo (se deu para salvar).
pub(crate) struct Connected {
    pub transport: SshTransport,
    pub events: Receiver<TransportEvent>,
    pub address: String,
    pub port: u16,
    pub host: Option<Host>,
    pub save_failed: bool,
}

/// Conecta (com TOFU pela UI) e, se autenticou, salva host/credencial. Sem Tauri além do
/// `Channel` de eventos, para ser testável.
pub(crate) async fn connect(
    store: Arc<Store>,
    prompts: Arc<PendingPrompts>,
    owner: &str,
    request: OpenSshRequest,
    on_event: Channel<SshEvent>,
) -> Result<Connected, CommandError> {
    validate_size(request.cols, request.rows)?;
    let port = validate_port(request.port, DEFAULT_PORT)?;
    let address = validate_address(&request.address)?;
    if let Some(login) = &request.login {
        validate_login(login)?;
    }
    if request.login.is_some() && request.credential_id.is_some() {
        return Err(CommandError::new(
            ErrorKind::InvalidInput,
            "use o login digitado ou o salvo, não os dois",
        ));
    }
    let replace = request.replace_equipment;
    if replace && request.login.is_none() {
        // A senha salva é do equipamento antigo.
        return Err(CommandError::new(
            ErrorKind::LoginRequired,
            "informe usuário e senha",
        ));
    }
    let mut legacy = request.legacy_algorithms;
    let plan = {
        let (store, address, login) = (Arc::clone(&store), address.clone(), request.login);
        let chosen = request.credential_id;
        blocking(move || {
            let plan = plan(&store, &address, port, login, chosen, legacy)?;
            plan.secret.check()?;
            Ok(plan)
        })
        .await?
    };

    let mut options = SshOptions::new(address.clone(), plan.username.clone());
    options.port = port;
    options.cols = request.cols;
    options.rows = request.rows;
    options.legacy_algorithms = plan.legacy_algorithms;
    let verifier = || {
        let previous = Previous::default();
        TofuVerifier::new(
            StoreKnownHosts {
                store: Arc::clone(&store),
                saved_credential: plan.saved_credential,
                replace,
                previous: Arc::clone(&previous),
            },
            ChannelPrompt {
                prompts: Arc::clone(&prompts),
                owner: owner.to_owned(),
                events: on_event.clone(),
                previous,
            },
        )
    };
    let used_saved_password = plan.typed.is_none();
    let used_key = matches!(plan.secret, Secret::Key { .. });
    let auth = || plan.secret.auth();
    let first = SshTransport::connect(options.clone(), auth(), verifier()).await;
    let (transport, events) = match first {
        // Só aceita algoritmos antigos: pergunta aqui mesmo, sem pedir o login de novo.
        // Nada foi autenticado ainda (a negociação falha antes da senha).
        Err(SshConnectError::NoCommonAlgorithm { kind }) if !options.legacy_algorithms => {
            let known = {
                let (store, address) = (Arc::clone(&store), address.clone());
                blocking(move || Ok(store.known_host(&address, port).ok().flatten().is_some()))
                    .await
                    .unwrap_or(false)
            };
            if !ask_legacy(&prompts, owner, &on_event, kind, known).await {
                return Err(SshConnectError::NoCommonAlgorithm { kind }.into());
            }
            options.legacy_algorithms = true;
            legacy = Some(true);
            SshTransport::connect(options, auth(), verifier()).await
        }
        other => other,
    }
    .map_err(|e| connect_error(e, used_saved_password, used_key))?;

    // Autenticou: agora sim salva. Falha aqui não derruba a sessão já aberta.
    let saved = {
        let (store, address, username) = (Arc::clone(&store), address.clone(), plan.username);
        let (typed, chosen) = (plan.typed, plan.chosen_credential);
        blocking(move || remember(&store, &address, port, &username, typed, chosen, legacy)).await
    };
    let (host, save_failed) = match saved {
        Ok(host) => (Some(host), false),
        Err(_) => (None, true),
    };
    Ok(Connected {
        transport,
        events,
        address,
        port,
        host,
        save_failed,
    })
}

/// "Conectar com algoritmos legados?" pela UI (mesmo registro de perguntas da host key, com
/// o mesmo prazo). Sem resposta, recusa ou aba fechada = não.
async fn ask_legacy(
    prompts: &Arc<PendingPrompts>,
    owner: &str,
    events: &Channel<SshEvent>,
    kind: &str,
    known: bool,
) -> bool {
    let Some(mut pending) = prompts.register(owner) else {
        return false;
    };
    let prompt_id = pending.id();
    let _close = CloseOnDrop { events, prompt_id };
    let shown = events.send(SshEvent::LegacyPrompt {
        prompt_id,
        kind: kind.to_owned(),
        known,
    });
    if shown.is_err() {
        return false;
    }
    tokio::time::timeout(DECISION_TIMEOUT, pending.wait())
        .await
        .unwrap_or(false)
}

/// Erro de conexão para a UI. Senha salva recusada tem categoria própria: a UI deve abrir o
/// login, e nunca repetir a senha salva (cada tentativa conta na conta TACACS/RADIUS).
fn connect_error(e: SshConnectError, used_saved_password: bool, used_key: bool) -> CommandError {
    if used_key && matches!(e, SshConnectError::AuthFailed) {
        return CommandError::new(
            ErrorKind::KeyRejected,
            "o equipamento não aceitou esta chave para este usuário",
        );
    }
    if used_saved_password && matches!(e, SshConnectError::AuthFailed) {
        return CommandError::new(
            ErrorKind::SavedPasswordRejected,
            "a senha salva foi recusada; informe a senha de novo",
        );
    }
    e.into()
}

// --------------------------------------------------------------- comandos

/// Host e credencial salvos para o endereço, para a UI decidir se pede login.
#[tauri::command]
pub async fn ssh_prepare(
    address: String,
    port: Option<u16>,
    store: State<'_, StoreState>,
) -> Result<SshPrepared, CommandError> {
    let port = validate_port(port, DEFAULT_PORT)?;
    let address = validate_address(&address)?;
    let store = store.get()?;
    blocking(move || prepare(&store, &address, port)).await
}

/// Conecta por SSH e abre a sessão. Ver o fluxo no topo do módulo.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn session_open_ssh(
    request: OpenSshRequest,
    on_output: Channel<InvokeResponseBody>,
    on_exit: Channel<ExitInfo>,
    on_event: Channel<SshEvent>,
    webview: Webview,
    sessions: State<'_, SessionManager>,
    store: State<'_, StoreState>,
    prompts: State<'_, Arc<PendingPrompts>>,
    pages: State<'_, PageGenerations>,
    slots: State<'_, ConnectSlots>,
    history: State<'_, HistoryHub>,
) -> Result<OpenedSsh, CommandError> {
    let owner = webview.label().to_owned();
    let generation = pages.current(&owner);
    // Antes de conectar: não abrir uma conexão que seria recusada.
    sessions.ensure_capacity()?;
    let store = store.get()?;
    // Conexões em andamento também têm teto (cada uma segura socket e task).
    let _slot = slots.try_acquire()?;
    let replaced = request.replace_equipment;
    let connected = connect(
        Arc::clone(&store),
        Arc::clone(prompts.inner()),
        &owner,
        request,
        on_event.clone(),
    )
    .await;
    if replaced {
        // Os arquivos do equipamento antigo. Vale também se o login falhou depois da troca.
        history.sweep();
    }
    let connected = connected?;

    let host_id = connected.host.as_ref().map(|h| h.id);
    if let Some(id) = host_id.filter(|_| replaced) {
        // Aba ainda aberta com o equipamento antigo: não guarda mais nada neste host.
        history.forget(id);
    }
    let typed = Arc::default();
    let sink = session_sink(
        ChannelSink {
            output: on_output,
            exit: on_exit,
        },
        host_id.map(|id| (store, id)),
        &typed,
        &history,
        true,
        move |event| {
            let _ = on_event.send(event.into());
        },
    );
    let session_id = open_session(
        &sessions,
        &pages,
        (&owner, generation),
        Box::new(connected.transport),
        connected.events,
        sink,
        typed,
    )?;
    Ok(OpenedSsh {
        session_id,
        address: connected.address,
        port: connected.port,
        host_id,
        description: connected.host.and_then(|h| h.description),
        save_failed: connected.save_failed,
    })
}

/// Resposta do usuário à pergunta de host key. **Não recebe a chave**: o backend grava a da
/// negociação pendente. Só a webview que abriu a conexão pode responder.
#[tauri::command]
pub fn ssh_host_key_answer(
    prompt_id: PromptId,
    accept: bool,
    webview: Webview,
    prompts: State<'_, Arc<PendingPrompts>>,
) -> Result<(), CommandError> {
    if prompts.answer(webview.label(), prompt_id, accept) {
        Ok(())
    } else {
        Err(CommandError::new(
            ErrorKind::NotFound,
            "a confirmação da chave expirou ou a conexão já terminou",
        ))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use rumvex_store::MemorySecretStore;

    fn store() -> Arc<Store> {
        Arc::new(Store::open_in_memory(Box::new(MemorySecretStore::new())).unwrap())
    }

    fn login(user: &str, password: &str, save: bool) -> LoginInput {
        LoginInput {
            username: user.into(),
            password: Password(Zeroizing::new(password.into())),
            save,
            key_path: None,
        }
    }

    #[test]
    fn senha_nao_aparece_no_debug() {
        let texto = format!("{:?}", login("noc", "s3nha-secreta", true));
        assert!(!texto.contains("s3nha"), "{texto}");
        assert!(texto.contains("***"));
    }

    #[test]
    fn pedido_desconhece_campos_extras() {
        // Ex.: a UI tentando mandar a chave a confiar junto.
        let json = r#"{"address":"198.51.100.101","cols":80,"rows":24,"fingerprint":"SHA256:x"}"#;
        assert!(serde_json::from_str::<OpenSshRequest>(json).is_err());
        let ok = r#"{"address":"198.51.100.101","cols":80,"rows":24,
            "login":{"username":"noc","password":"x","save":true}}"#;
        let pedido: OpenSshRequest = serde_json::from_str(ok).unwrap();
        assert_eq!(pedido.port, None);
        assert!(pedido.login.unwrap().save);
    }

    #[test]
    fn validacoes_de_entrada() {
        assert_eq!(validate_port(None, 22).unwrap(), 22);
        assert_eq!(validate_port(Some(2222), 22).unwrap(), 2222);
        assert!(validate_port(Some(0), 22).is_err());
        assert_eq!(validate_address(" Router.LOCAL ").unwrap(), "router.local");
        assert!(validate_address("-oProxyCommand=calc").is_err());
        assert!(validate_address("198.51.100.101; rm").is_err());

        assert!(validate_login(&login("noc", "x", false)).is_ok());
        assert!(validate_login(&login("  ", "x", false)).is_err());
        assert!(validate_login(&login("no\nc", "x", false)).is_err());
        assert!(validate_login(&login("noc", "", false)).is_err());
        assert!(validate_login(&login("noc", &"x".repeat(MAX_PASSWORD + 1), false)).is_err());
        assert!(validate_login(&login(&"u".repeat(129), "x", false)).is_err());
        // Bidi/zero-width: recusados antes de ir ao servidor (mesma regra do store).
        assert!(validate_login(&login("no\u{202E}c", "x", false)).is_err());
        assert!(validate_login(&login("no\u{200B}c", "x", false)).is_err());
    }

    #[test]
    fn prepare_de_ip_novo_pede_login_com_a_ultima_credencial() {
        let s = store();
        let h = s.ensure_host("198.51.100.101", 22, Protocol::Ssh).unwrap();
        s.remember_login(h.id, "noc", "x", true).unwrap();
        s.mark_host_used(h.id).unwrap();

        let p = prepare(&s, "198.51.100.109", 22).unwrap();
        assert!(p.needs_login);
        assert_eq!(p.host_id, None);
        assert_eq!(p.suggested_username.as_deref(), Some("noc"));
    }

    #[test]
    fn prepare_de_host_com_senha_salva_entra_direto_e_nao_devolve_senha() {
        let s = store();
        let h = s.ensure_host("198.51.100.101", 22, Protocol::Ssh).unwrap();
        s.remember_login(h.id, "noc", "s3nha-secreta", true)
            .unwrap();

        let p = prepare(&s, "198.51.100.101", 22).unwrap();
        assert!(!p.needs_login);
        assert_eq!(p.host_id, Some(h.id));
        assert!(p.credential.as_ref().unwrap().has_password);
        let json = serde_json::to_string(&p).unwrap();
        assert!(!json.contains("s3nha"), "{json}");
    }

    #[test]
    fn prepare_de_host_sem_senha_pede_login_com_o_usuario_dele() {
        let s = store();
        let h = s.ensure_host("198.51.100.101", 22, Protocol::Ssh).unwrap();
        s.remember_login(h.id, "admin", "x", false).unwrap();
        let p = prepare(&s, "198.51.100.101", 22).unwrap();
        assert!(p.needs_login);
        assert_eq!(p.suggested_username.as_deref(), Some("admin"));
    }

    #[test]
    fn login_salvo_escolhido_usa_a_senha_do_cofre_e_vira_o_login_do_host() {
        let s = store();
        let outro = s.ensure_host("192.0.2.2", 22, Protocol::Ssh).unwrap();
        s.remember_login(outro.id, "noc", "s3nha", true).unwrap();
        let cred = s.host(outro.id).unwrap().credential_id.unwrap();

        // Host novo, sem credencial: o escolhido vale mesmo assim.
        let p = plan(&s, "192.0.2.1", 22, None, Some(cred), None).unwrap();
        assert_eq!(p.username, "noc");
        assert!(matches!(&p.secret, Secret::Password(s) if s.as_str() == "s3nha"));
        assert!(p.typed.is_none());
        assert_eq!(p.saved_credential, None);
        assert_eq!(p.chosen_credential, Some(cred));

        let host = remember(&s, "192.0.2.1", 22, "noc", None, Some(cred), None).unwrap();
        assert_eq!(host.credential_id, Some(cred));
    }

    #[test]
    fn login_salvo_escolhido_sem_senha_pede_login() {
        let s = store();
        let h = s.ensure_host("192.0.2.2", 22, Protocol::Ssh).unwrap();
        s.remember_login(h.id, "noc", "x", false).unwrap();
        let cred = s.host(h.id).unwrap().credential_id.unwrap();
        let erro = plan(&s, "192.0.2.1", 22, None, Some(cred), None)
            .err()
            .unwrap();
        assert_eq!(erro.kind, ErrorKind::LoginRequired);
    }

    #[test]
    fn plano_sem_login_e_sem_senha_salva_pede_login() {
        let s = store();
        let erro = plan(&s, "198.51.100.101", 22, None, None, None)
            .err()
            .unwrap();
        assert_eq!(erro.kind, ErrorKind::LoginRequired);
    }

    #[test]
    fn plano_usa_a_senha_salva_e_o_legado_do_host() {
        let s = store();
        let h = s.ensure_host("198.51.100.101", 22, Protocol::Ssh).unwrap();
        s.remember_login(h.id, "noc", "salva", true).unwrap();
        s.set_host_legacy_algorithms(h.id, true).unwrap();

        let p = plan(&s, "198.51.100.101", 22, None, None, None).unwrap();
        assert_eq!(p.username, "noc");
        assert!(matches!(&p.secret, Secret::Password(s) if s.as_str() == "salva"));
        assert!(p.legacy_algorithms);
        assert!(p.typed.is_none(), "credencial salva não é regravada");

        // Pedido explícito ganha do salvo.
        assert!(
            !plan(&s, "198.51.100.101", 22, None, None, Some(false))
                .unwrap()
                .legacy_algorithms
        );
    }

    #[test]
    fn plano_com_login_leva_a_senha_e_a_escolha_de_salvar() {
        let s = store();
        let p = plan(
            &s,
            "198.51.100.101",
            22,
            Some(login(" noc ", "x", true)),
            None,
            None,
        )
        .unwrap();
        assert_eq!(p.username, "noc");
        let typed = p.typed.unwrap();
        assert_eq!(typed.password.as_str(), "x");
        assert!(typed.save);
        let p = plan(
            &s,
            "198.51.100.101",
            22,
            Some(login("noc", "x", false)),
            None,
            None,
        )
        .unwrap();
        assert!(!p.typed.unwrap().save);
    }

    #[test]
    fn senha_salva_recusada_tem_categoria_propria() {
        assert_eq!(
            connect_error(SshConnectError::AuthFailed, true, false).kind,
            ErrorKind::SavedPasswordRejected
        );
        assert_eq!(
            connect_error(SshConnectError::AuthFailed, false, false).kind,
            ErrorKind::AuthFailed
        );
        assert_eq!(
            connect_error(SshConnectError::Timeout, true, false).kind,
            ErrorKind::Timeout
        );
    }

    #[test]
    fn remember_cria_host_liga_credencial_e_marca_acesso() {
        let s = store();
        let typed = TypedLogin {
            password: Zeroizing::new("x".into()),
            save: true,
            key_path: None,
        };
        let host = remember(
            &s,
            "198.51.100.101",
            22,
            "noc",
            Some(typed),
            None,
            Some(true),
        )
        .unwrap();
        assert!(host.legacy_algorithms);
        assert!(host.last_used_at.is_some());
        let cred = host.credential_id.unwrap();
        assert!(s.credential_has_password(cred).unwrap());

        // Conexão seguinte com a credencial salva: não mexe na credencial.
        let again = remember(&s, "198.51.100.101", 22, "noc", None, None, None).unwrap();
        assert_eq!(again.id, host.id);
        assert_eq!(again.credential_id, Some(cred));
    }

    #[test]
    fn eventos_serializam_com_tipo() {
        let json = serde_json::to_string(&SshEvent::HostKeyPrompt {
            prompt_id: 1,
            address: "198.51.100.101".into(),
            port: 22,
            algorithm: "ssh-ed25519".into(),
            fingerprint: "SHA256:abc".into(),
            previous_fingerprint: None,
        })
        .unwrap();
        assert_eq!(
            json,
            r#"{"type":"hostKeyPrompt","promptId":1,"address":"198.51.100.101","port":22,"algorithm":"ssh-ed25519","fingerprint":"SHA256:abc","previousFingerprint":null}"#
        );
        let json = serde_json::to_string(&SshEvent::HostKeyPromptClosed { prompt_id: 1 }).unwrap();
        assert_eq!(json, r#"{"type":"hostKeyPromptClosed","promptId":1}"#);
        let json = serde_json::to_string(&SshEvent::NameDetected {
            name: "SW-01".into(),
        })
        .unwrap();
        assert_eq!(json, r#"{"type":"nameDetected","name":"SW-01"}"#);
    }

    #[test]
    fn registro_de_host_keys_no_store_bloqueia_outro_tipo() {
        let s = store();
        let known = StoreKnownHosts {
            store: Arc::clone(&s),
            saved_credential: None,
            replace: false,
            previous: Previous::default(),
        };
        let ed = HostKey {
            algorithm: "ssh-ed25519".into(),
            fingerprint: "SHA256:a".into(),
        };
        let rsa = HostKey {
            algorithm: "ssh-rsa".into(),
            fingerprint: "SHA256:b".into(),
        };
        assert_eq!(
            known.check("198.51.100.101", 22, &ed),
            Ok(KnownKey::Unknown)
        );
        known.trust("198.51.100.101", 22, &ed).unwrap();
        assert_eq!(
            known.check("198.51.100.101", 22, &ed),
            Ok(KnownKey::Trusted)
        );
        assert_eq!(
            known.check("198.51.100.101", 22, &rsa),
            Ok(KnownKey::Changed)
        );
        assert!(
            known.trust("198.51.100.101", 22, &rsa).is_err(),
            "nunca substitui"
        );
    }

    #[test]
    fn senha_salva_nao_vai_se_o_host_mudou_de_credencial_no_meio() {
        let s = store();
        let h = s.ensure_host("192.0.2.1", 22, Protocol::Ssh).unwrap();
        s.remember_login(h.id, "noc", "x", true).unwrap();
        let known = StoreKnownHosts {
            store: Arc::clone(&s),
            saved_credential: s.host(h.id).unwrap().credential_id,
            replace: false,
            previous: Previous::default(),
        };
        let key = HostKey {
            algorithm: "ssh-ed25519".into(),
            fingerprint: "SHA256:a".into(),
        };
        assert_eq!(known.check("192.0.2.1", 22, &key), Ok(KnownKey::Unknown));
        known.trust("192.0.2.1", 22, &key).unwrap();
        assert_eq!(known.check("192.0.2.1", 22, &key), Ok(KnownKey::Trusted));
        // Outra aba esqueceu a chave (ou trocou o equipamento) durante a conexão.
        s.forget_host_key("192.0.2.1", 22).unwrap();
        assert!(known.check("192.0.2.1", 22, &key).is_err());
        assert!(known.trust("192.0.2.1", 22, &key).is_err());
    }

    /// Eventos de nome gerados por uma sequência de saídas do terminal.
    fn eventos_de_nome(s: &Arc<Store>, host_id: Id, saidas: &[&str]) -> Vec<serde_json::Value> {
        let vistos: Arc<Mutex<Vec<serde_json::Value>>> = Arc::default();
        let guardados = Arc::clone(&vistos);
        let eventos: Channel<SshEvent> = Channel::new(move |body| {
            if let InvokeResponseBody::Json(json) = body {
                guardados
                    .lock()
                    .unwrap()
                    .push(serde_json::from_str(&json).unwrap());
            }
            Ok(())
        });
        let base = ChannelSink {
            output: Channel::new(|_| Ok(())),
            exit: Channel::new(|_| Ok(())),
        };
        let sink = session_sink(
            base,
            Some((Arc::clone(s), host_id)),
            &Arc::default(),
            &HistoryHub::default(),
            true,
            move |event| {
                let _ = eventos.send(event.into());
            },
        );
        for saida in saidas {
            sink.output(saida.as_bytes().to_vec());
        }
        let vistos = vistos.lock().unwrap();
        vistos.clone()
    }

    #[test]
    fn salto_a_partir_de_prompt_generico_sugere_mas_nao_grava() {
        let s = store();
        let id = s.ensure_host("192.0.2.1", 22, Protocol::Ssh).unwrap().id;
        let saidas = ["Router#", "telnet 192.0.2.9\r\n", "RTR-CORE-01#"];
        let v = eventos_de_nome(&s, id, &saidas);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0]["type"], "nameNeeded");
        assert!(v[0]["suggestion"].is_null());
        assert_eq!(v[1]["suggestion"], "RTR-CORE-01");
        assert_eq!(s.host(id).unwrap().description, None);

        s.set_description(id, Some("Padaria")).unwrap();
        assert!(eventos_de_nome(&s, id, &saidas).is_empty(), "já tem nome");
        assert_eq!(
            eventos_de_nome(&s, id, &["\r\nMERCADO-01#"])[0]["type"],
            "nameDiffers"
        );
    }

    // ----------------------------------------------------------------------------------
    // Ponta a ponta contra o OpenSSH de teste (`test-infra/up.ps1`):
    // `cargo test -p rumvex --lib -- --ignored`

    mod docker {
        use super::*;
        use std::sync::Mutex;

        use rumvex_core::session::SessionEnd;
        use serde_json::Value;

        const PORTA: u16 = 2222;
        const SENHA: &str = "rumvex-teste";
        const DONO: &str = "main";

        /// Canal de eventos que guarda tudo e responde à pergunta de host key com `aceitar`.
        fn canal(
            prompts: &Arc<PendingPrompts>,
            aceitar: bool,
        ) -> (Channel<SshEvent>, Arc<Mutex<Vec<Value>>>) {
            let vistos: Arc<Mutex<Vec<Value>>> = Arc::default();
            let (prompts, guardados) = (Arc::clone(prompts), Arc::clone(&vistos));
            let canal = Channel::new(move |body| {
                let InvokeResponseBody::Json(json) = body else {
                    panic!("evento deveria ser JSON");
                };
                let evento: Value = serde_json::from_str(&json).unwrap();
                if evento["type"] == "hostKeyPrompt" {
                    let id = evento["promptId"].as_u64().unwrap();
                    assert!(prompts.answer(DONO, id, aceitar));
                }
                guardados.lock().unwrap().push(evento);
                Ok(())
            });
            (canal, vistos)
        }

        fn tipos(eventos: &Mutex<Vec<Value>>) -> Vec<String> {
            eventos
                .lock()
                .unwrap()
                .iter()
                .map(|e| e["type"].as_str().unwrap().to_owned())
                .collect()
        }

        fn pedido(login: Option<LoginInput>) -> OpenSshRequest {
            OpenSshRequest {
                address: "127.0.0.1".into(),
                port: Some(PORTA),
                login,
                credential_id: None,
                legacy_algorithms: None,
                replace_equipment: false,
                cols: 80,
                rows: 24,
            }
        }

        fn rodar<F: std::future::Future>(f: F) -> F::Output {
            tauri::async_runtime::block_on(f)
        }

        #[test]
        #[ignore = "precisa de test-infra/up.ps1"]
        fn primeiro_acesso_pergunta_a_chave_salva_login_e_o_segundo_entra_direto() {
            rodar(async {
                let s = store();
                let prompts = Arc::new(PendingPrompts::new());

                // 1º acesso: login digitado com "salvar"; chave nova aceita.
                let (eventos, vistos) = canal(&prompts, true);
                let c = connect(
                    Arc::clone(&s),
                    Arc::clone(&prompts),
                    DONO,
                    pedido(Some(login("rumvex", SENHA, true))),
                    eventos,
                )
                .await
                .unwrap_or_else(|e| panic!("{e:?}"));
                assert_eq!(tipos(&vistos), ["hostKeyPrompt", "hostKeyPromptClosed"]);
                assert!(!c.save_failed);
                let host = c.host.clone().unwrap();
                assert!(host.last_used_at.is_some());
                assert!(s.known_host("127.0.0.1", PORTA).unwrap().is_some());
                assert!(prompts.is_empty());
                drop(c);

                let p = prepare(&s, "127.0.0.1", PORTA).unwrap();
                assert!(!p.needs_login, "senha salva: entra direto");

                // 2º acesso: sem login e sem pergunta de chave.
                let (eventos, vistos) = canal(&prompts, false);
                let c = connect(Arc::clone(&s), prompts, DONO, pedido(None), eventos)
                    .await
                    .unwrap_or_else(|e| panic!("{e:?}"));
                assert!(tipos(&vistos).is_empty(), "chave já confiada não pergunta");
                assert_eq!(c.host.unwrap().id, host.id);
            });
        }

        #[test]
        #[ignore = "precisa de test-infra/up.ps1"]
        fn login_por_chave_entra_e_o_segundo_acesso_nao_pede_nada() {
            rodar(async {
                let s = store();
                let prompts = Arc::new(PendingPrompts::new());
                let arquivo = concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../test-infra/ssh/keys/id_ed25519"
                );
                let com_chave = |usuario| LoginInput {
                    key_path: Some(arquivo.into()),
                    ..login(usuario, "", false)
                };
                let tentar = |login| {
                    let (eventos, _) = canal(&prompts, true);
                    connect(
                        Arc::clone(&s),
                        Arc::clone(&prompts),
                        DONO,
                        pedido(login),
                        eventos,
                    )
                };

                // Usuário sem esta chave: erro próprio, e nada fica salvo.
                let erro = tentar(Some(com_chave("outro"))).await.err().unwrap();
                assert_eq!(erro.kind, ErrorKind::KeyRejected);
                assert!(s.credentials().unwrap().is_empty());

                let c = tentar(Some(com_chave("rumvex")))
                    .await
                    .unwrap_or_else(|e| panic!("{e:?}"));
                assert!(!c.save_failed);
                drop(c);
                assert!(!prepare(&s, "127.0.0.1", PORTA).unwrap().needs_login);
                tentar(None).await.unwrap_or_else(|e| panic!("{e:?}"));
            });
        }

        #[test]
        #[ignore = "precisa de test-infra/up.ps1"]
        fn outro_equipamento_so_troca_a_chave_se_o_usuario_aceitar_a_nova() {
            rodar(async {
                let s = store();
                let prompts = Arc::new(PendingPrompts::new());
                let antigo = s.ensure_host("127.0.0.1", PORTA, Protocol::Ssh).unwrap();
                s.set_description(antigo.id, Some("Padaria")).unwrap();
                s.remember_login(antigo.id, "velho", "senha-velha", true)
                    .unwrap();
                s.trust_host_key("127.0.0.1", PORTA, "ssh-ed25519", "SHA256:antiga")
                    .unwrap();
                let trocar = |login| OpenSshRequest {
                    replace_equipment: true,
                    ..pedido(login)
                };
                let tentar = |pedido, aceitar| {
                    let (eventos, vistos) = canal(&prompts, aceitar);
                    let (s, prompts) = (Arc::clone(&s), Arc::clone(&prompts));
                    async move { (connect(s, prompts, DONO, pedido, eventos).await, vistos) }
                };

                // Sem login digitado: nunca usa a senha do equipamento antigo.
                let (r, vistos) = tentar(trocar(None), true).await;
                assert_eq!(r.err().unwrap().kind, ErrorKind::LoginRequired);
                assert!(tipos(&vistos).is_empty());

                // Recusou a chave nova: tudo como antes, e segue bloqueado.
                let digitado = || Some(login("rumvex", SENHA, true));
                let (r, vistos) = tentar(trocar(digitado()), false).await;
                assert_eq!(r.err().unwrap().kind, ErrorKind::HostKeyNotTrusted);
                assert_eq!(
                    vistos.lock().unwrap()[0]["previousFingerprint"],
                    "SHA256:antiga"
                );
                let h = s.host(antigo.id).unwrap();
                assert_eq!(h.description.as_deref(), Some("Padaria"));
                assert!(h.credential_id.is_some());
                let (r, _) = tentar(pedido(None), true).await;
                assert_eq!(r.err().unwrap().kind, ErrorKind::HostKeyChanged);

                // Aceitou: equipamento novo, sem nada do antigo.
                let (r, _) = tentar(trocar(digitado()), true).await;
                let h = r.unwrap_or_else(|e| panic!("{e:?}")).host.unwrap();
                assert_eq!(h.id, antigo.id);
                assert_eq!(h.description, None);
                assert_eq!(h.previous_description.as_deref(), Some("Padaria"));
                let c = s.credential(h.credential_id.unwrap()).unwrap();
                assert_eq!(c.username, "rumvex");
            });
        }

        #[test]
        #[ignore = "precisa de test-infra/up.ps1"]
        fn senha_errada_nao_salva_nada() {
            rodar(async {
                let s = store();
                let prompts = Arc::new(PendingPrompts::new());
                let (eventos, _) = canal(&prompts, true);
                let erro = connect(
                    Arc::clone(&s),
                    prompts,
                    DONO,
                    pedido(Some(login("rumvex", "senha-errada", true))),
                    eventos,
                )
                .await
                .err()
                .unwrap();
                assert_eq!(erro.kind, ErrorKind::AuthFailed);
                assert!(
                    s.credentials().unwrap().is_empty(),
                    "senha errada não vai ao cofre"
                );
                assert!(s.hosts().unwrap().is_empty());
            });
        }

        #[test]
        #[ignore = "precisa de test-infra/up.ps1"]
        fn chave_recusada_nao_grava_nem_faz_login() {
            rodar(async {
                let s = store();
                let prompts = Arc::new(PendingPrompts::new());
                let (eventos, vistos) = canal(&prompts, false);
                let erro = connect(
                    Arc::clone(&s),
                    Arc::clone(&prompts),
                    DONO,
                    pedido(Some(login("rumvex", SENHA, true))),
                    eventos,
                )
                .await
                .err()
                .unwrap();
                assert_eq!(erro.kind, ErrorKind::HostKeyNotTrusted);
                assert_eq!(tipos(&vistos), ["hostKeyPrompt", "hostKeyPromptClosed"]);
                assert!(s.known_host("127.0.0.1", PORTA).unwrap().is_none());
                assert!(s.credentials().unwrap().is_empty());
                assert!(prompts.is_empty());
            });
        }

        #[test]
        #[ignore = "precisa de test-infra/up.ps1"]
        fn chave_diferente_da_salva_bloqueia_sem_perguntar() {
            rodar(async {
                let s = store();
                s.trust_host_key("127.0.0.1", PORTA, "ssh-ed25519", "SHA256:outra")
                    .unwrap();
                let prompts = Arc::new(PendingPrompts::new());
                let (eventos, vistos) = canal(&prompts, true);
                let erro = connect(
                    Arc::clone(&s),
                    prompts,
                    DONO,
                    pedido(Some(login("rumvex", SENHA, true))),
                    eventos,
                )
                .await
                .err()
                .unwrap();
                assert_eq!(erro.kind, ErrorKind::HostKeyChanged);
                assert!(tipos(&vistos).is_empty());
                assert!(s.credentials().unwrap().is_empty());
            });
        }

        #[test]
        #[ignore = "precisa de test-infra/up.ps1"]
        fn nome_do_prompt_vira_description_e_evento() {
            rodar(async {
                let s = store();
                let prompts = Arc::new(PendingPrompts::new());
                let (eventos, vistos) = canal(&prompts, true);
                let c = connect(
                    Arc::clone(&s),
                    prompts,
                    DONO,
                    pedido(Some(login("rumvex", SENHA, false))),
                    eventos.clone(),
                )
                .await
                .unwrap_or_else(|e| panic!("{e:?}"));
                let host_id = c.host.as_ref().map(|h| h.id);

                let dir = std::env::temp_dir().join(format!("rumvex-ssh-{}", std::process::id()));
                let hub = HistoryHub::open(Some(Arc::clone(&s)), Some(dir.clone()));
                let history = hub.get().unwrap();
                history.set_enabled(host_id.unwrap(), true).unwrap();

                let (fim_tx, fim_rx) = std::sync::mpsc::channel::<SessionEnd>();
                let base = ChannelSink {
                    output: Channel::new(|_| Ok(())),
                    exit: Channel::new(move |body| {
                        if let InvokeResponseBody::Json(json) = body {
                            let v: Value = serde_json::from_str(&json).unwrap();
                            let _ = fim_tx.send(SessionEnd {
                                code: v["code"].as_u64().map(|c| c as u32),
                                connection_lost: v["connectionLost"].as_bool().unwrap(),
                            });
                        }
                        Ok(())
                    }),
                };
                let sink = session_sink(
                    base,
                    host_id.map(|id| (Arc::clone(&s), id)),
                    &Arc::default(),
                    &hub,
                    true,
                    move |event| {
                        let _ = eventos.send(event.into());
                    },
                );
                let manager = SessionManager::new();
                let id = manager
                    .open(DONO, Box::new(c.transport), c.events, sink)
                    .unwrap();
                // O shell de teste mostra `usuario@LAB-SSH-01:~$`.
                let mut nome = None;
                for _ in 0..100 {
                    nome = s.host(host_id.unwrap()).unwrap().description;
                    if nome.is_some() {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
                assert_eq!(nome.as_deref(), Some("LAB-SSH-01"));
                assert!(
                    tipos(&vistos).contains(&"nameDetected".to_owned()),
                    "{:?}",
                    tipos(&vistos)
                );

                manager.write(DONO, id, b"exit 0\n").unwrap();
                let fim = tokio::task::spawn_blocking(move || {
                    fim_rx.recv_timeout(std::time::Duration::from_secs(10))
                })
                .await
                .unwrap()
                .unwrap();
                assert_eq!(fim.code, Some(0));
                assert!(!fim.connection_lost);

                // O histórico guardou o texto limpo da sessão.
                hub.finish_all();
                let sessoes = history.sessions(host_id.unwrap()).unwrap();
                let text = history.read(sessoes[0].id, None).unwrap().text;
                println!("{text}");
                assert!(
                    text.contains("LAB-SSH-01") && text.contains("exit 0\n"),
                    "{text}"
                );
                assert!(!text.contains('\u{1b}'));
                assert!(tipos(&vistos).contains(&"historyStatus".to_owned()));
                let _ = std::fs::remove_dir_all(&dir);
            });
        }
    }

    #[test]
    fn login_por_chave_lembra_o_arquivo_e_guarda_a_senha_dela_separada() {
        const KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----\nteste\n";
        let s = store();
        let arquivo = std::env::temp_dir().join(format!("rumvex-login-{}", std::process::id()));
        std::fs::write(&arquivo, KEY).unwrap();
        let caminho = arquivo.to_str().unwrap().to_owned();
        let com_chave = LoginInput {
            key_path: Some(format!("\"{caminho}\"")),
            ..login("noc", "senha-da-chave", true)
        };
        assert!(validate_login(&com_chave).is_ok());

        let p = plan(&s, "198.51.100.7", 22, Some(com_chave), None, None).unwrap();
        let eh_a_chave = |secret: &Secret| {
            matches!(secret, Secret::Key { key, passphrase }
                if key.as_str() == KEY
                    && passphrase.as_ref().is_some_and(|p| p.as_str() == "senha-da-chave"))
        };
        assert!(eh_a_chave(&p.secret));
        let host = remember(&s, "198.51.100.7", 22, "noc", p.typed, None, None).unwrap();

        // Próxima vez: entra sozinho, sem pedir login.
        let pronto = prepare(&s, "198.51.100.7", 22).unwrap();
        assert!(!pronto.needs_login);
        let credencial = pronto.credential.unwrap();
        assert_eq!(credencial.key_path.as_deref(), Some(caminho.as_str()));
        // A senha da chave não vira senha de login: o Telnet não tem o que digitar.
        assert!(!credencial.has_password);
        let id = host.credential_id.unwrap();
        assert!(s.credential_password(id).unwrap().is_none());
        let p = plan(&s, "198.51.100.7", 22, None, None, None).unwrap();
        assert!(eh_a_chave(&p.secret));
        let p = plan(&s, "198.51.100.8", 22, None, Some(id), None).unwrap();
        assert!(eh_a_chave(&p.secret));

        // Arquivo sumiu: erro de chave, e não um pedido com a senha dela como senha de login.
        std::fs::remove_file(&arquivo).unwrap();
        let erro = plan(&s, "198.51.100.7", 22, None, None, None)
            .err()
            .unwrap();
        assert_eq!(erro.kind, ErrorKind::InvalidKey);
    }

    #[test]
    fn chave_recusada_tem_erro_proprio_e_senha_vazia_so_com_chave() {
        for salva in [true, false] {
            let erro = connect_error(SshConnectError::AuthFailed, salva, true);
            assert_eq!(erro.kind, ErrorKind::KeyRejected);
        }
        let ruim = Secret::Key {
            key: Zeroizing::new("-----BEGIN OPENSSH PRIVATE KEY-----\nx".into()),
            passphrase: None,
        };
        assert!(matches!(ruim.check(), Err(SshConnectError::InvalidKey)));
        let sem_senha = |key_path| LoginInput {
            key_path,
            ..login("noc", "", false)
        };
        assert!(validate_login(&sem_senha(None)).is_err());
        assert!(validate_login(&sem_senha(Some("x".into()))).is_ok());
    }
}

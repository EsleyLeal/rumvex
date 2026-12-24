//! TOFU (*trust on first use*) da host key SSH (ADR-0003).
//!
//! - Chave igual à registrada: conecta.
//! - Chave diferente da registrada, **de qualquer tipo**: bloqueia (`Changed`).
//! - Chave nunca vista: pergunta ao usuário (com prazo) e só grava se ele aceitar.
//! - Falha ao consultar ou gravar o registro: recusa (*fail-closed*).
//!
//! O registro ([`KnownHosts`]) e a pergunta ([`HostKeyPrompt`]) são traits: o core não conhece
//! banco nem UI. [`PendingPrompts`] guarda as perguntas em aberto e liga a resposta da UI à
//! conexão certa; a UI responde só "sim/não" para um id — nunca envia a chave a gravar.

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use thiserror::Error;
use tokio::sync::oneshot;

use super::{HostKey, HostKeyRejection, HostKeyVerifier};

/// Prazo padrão para o usuário confirmar uma chave nova.
pub const DECISION_TIMEOUT: Duration = Duration::from_secs(120);
/// Máximo de perguntas de host key abertas ao mesmo tempo (bug de UI abrindo em loop).
pub const MAX_PENDING: usize = 16;

/// Situação da chave apresentada em relação ao registro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnownKey {
    /// Igual à registrada para o host/porta.
    Trusted,
    /// Nenhuma chave registrada para o host/porta.
    Unknown,
    /// Há outra chave registrada (tipo ou fingerprint diferente).
    Changed,
}

/// O registro de host keys falhou (banco indisponível etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("registro de host keys indisponível")]
pub struct KnownHostsError;

/// Registro das host keys confiadas, por (host normalizado, porta).
pub trait KnownHosts: Send + Sync + 'static {
    /// Compara com a chave registrada. Qualquer diferença (tipo ou fingerprint) é `Changed`.
    fn check(&self, host: &str, port: u16, key: &HostKey) -> Result<KnownKey, KnownHostsError>;
    /// Grava a chave aceita. **Nunca** substitui uma existente (devolve erro).
    fn trust(&self, host: &str, port: u16, key: &HostKey) -> Result<(), KnownHostsError>;
}

/// Pergunta ao usuário se confia numa chave nova. `true` = aceitou.
///
/// O futuro pode ser descartado a qualquer momento (prazo esgotado, conexão encerrada): a
/// implementação deve fechar a pergunta na UI quando isso acontecer.
pub trait HostKeyPrompt: Send + Sync + 'static {
    fn ask(&self, host: &str, port: u16, key: &HostKey) -> impl Future<Output = bool> + Send;
}

/// [`HostKeyVerifier`] com TOFU sobre um registro e uma forma de perguntar.
#[derive(Debug)]
pub struct TofuVerifier<K, P> {
    known: K,
    prompt: P,
    decision_timeout: Duration,
}

impl<K, P> TofuVerifier<K, P> {
    pub fn new(known: K, prompt: P) -> Self {
        Self {
            known,
            prompt,
            decision_timeout: DECISION_TIMEOUT,
        }
    }

    /// Troca o prazo da confirmação (o core ainda aplica o teto de 5 min dele).
    pub fn with_decision_timeout(mut self, timeout: Duration) -> Self {
        self.decision_timeout = timeout;
        self
    }
}

impl<K: KnownHosts, P: HostKeyPrompt> HostKeyVerifier for TofuVerifier<K, P> {
    async fn verify(&self, host: &str, port: u16, key: &HostKey) -> Result<(), HostKeyRejection> {
        match self.known.check(host, port, key) {
            Ok(KnownKey::Trusted) => return Ok(()),
            Ok(KnownKey::Changed) => return Err(HostKeyRejection::Changed),
            Ok(KnownKey::Unknown) => {}
            Err(KnownHostsError) => return Err(HostKeyRejection::NotTrusted),
        }
        let accepted =
            tokio::time::timeout(self.decision_timeout, self.prompt.ask(host, port, key))
                .await
                .unwrap_or(false);
        if !accepted {
            return Err(HostKeyRejection::NotTrusted);
        }
        // A chave gravada é a recebida da negociação, nunca uma vinda da UI.
        match self.known.trust(host, port, key) {
            Ok(()) => Ok(()),
            // Outra conexão pode ter gravado uma chave enquanto o usuário decidia: reconfere.
            Err(KnownHostsError) => match self.known.check(host, port, key) {
                Ok(KnownKey::Trusted) => Ok(()),
                Ok(KnownKey::Changed) => Err(HostKeyRejection::Changed),
                Ok(KnownKey::Unknown) | Err(KnownHostsError) => Err(HostKeyRejection::NotTrusted),
            },
        }
    }
}

/// Id de uma pergunta de host key em aberto (nunca reutilizado enquanto o app roda).
pub type PromptId = u64;

struct Waiting {
    owner: String,
    reply: oneshot::Sender<bool>,
}

/// Perguntas de host key em aberto, cada uma com um **dono** (na casca Tauri, o label da
/// webview). Resposta de outro dono é ignorada, como se a pergunta não existisse.
#[derive(Default)]
pub struct PendingPrompts {
    waiting: Mutex<HashMap<PromptId, Waiting>>,
    last_id: AtomicU64,
}

impl std::fmt::Debug for PendingPrompts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingPrompts")
            .field("waiting", &self.len())
            .finish()
    }
}

impl PendingPrompts {
    pub fn new() -> Self {
        Self::default()
    }

    /// Abre uma pergunta em nome de `owner`. `None` se já há [`MAX_PENDING`] abertas.
    /// A pergunta some sozinha quando o [`PendingPrompt`] é descartado.
    pub fn register(self: &Arc<Self>, owner: &str) -> Option<PendingPrompt> {
        let (tx, rx) = oneshot::channel();
        let mut waiting = lock(&self.waiting);
        if waiting.len() >= MAX_PENDING {
            return None;
        }
        let id = self.last_id.fetch_add(1, Ordering::Relaxed) + 1;
        waiting.insert(
            id,
            Waiting {
                owner: owner.to_owned(),
                reply: tx,
            },
        );
        Some(PendingPrompt {
            id,
            reply: rx,
            prompts: Arc::clone(self),
        })
    }

    /// Entrega a resposta do usuário. `false` se a pergunta não existe (já respondida,
    /// expirada, conexão encerrada) ou é de outro dono.
    pub fn answer(&self, owner: &str, id: PromptId, accept: bool) -> bool {
        let waiting = {
            let mut map = lock(&self.waiting);
            match map.get(&id) {
                Some(w) if w.owner == owner => map.remove(&id),
                _ => None,
            }
        };
        match waiting {
            Some(w) => w.reply.send(accept).is_ok(),
            None => false,
        }
    }

    /// Recusa todas as perguntas de um dono (ex.: a página recarregou). Devolve quantas.
    pub fn cancel_owned_by(&self, owner: &str) -> usize {
        let mut map = lock(&self.waiting);
        let before = map.len();
        // Descartar o remetente = o lado que espera recebe "não".
        map.retain(|_, w| w.owner != owner);
        before - map.len()
    }

    /// Perguntas em aberto.
    pub fn len(&self) -> usize {
        lock(&self.waiting).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Uma pergunta em aberto. Descartar = a pergunta é removida (resposta tardia é ignorada).
pub struct PendingPrompt {
    id: PromptId,
    reply: oneshot::Receiver<bool>,
    prompts: Arc<PendingPrompts>,
}

impl std::fmt::Debug for PendingPrompt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingPrompt")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl PendingPrompt {
    pub fn id(&self) -> PromptId {
        self.id
    }

    /// Espera a resposta. Pergunta cancelada = `false`.
    pub async fn wait(&mut self) -> bool {
        (&mut self.reply).await.unwrap_or(false)
    }
}

impl Drop for PendingPrompt {
    fn drop(&mut self) {
        lock(&self.prompts.waiting).remove(&self.id);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn chave(fp: &str) -> HostKey {
        HostKey {
            algorithm: "ssh-ed25519".into(),
            fingerprint: format!("SHA256:{fp}"),
        }
    }

    /// Registro em memória que imita o store: uma chave por (host, porta), sem upsert.
    #[derive(Default, Clone)]
    struct Registro {
        chaves: Arc<Mutex<HashMap<(String, u16), HostKey>>>,
        quebrado: bool,
    }

    impl KnownHosts for Registro {
        fn check(&self, host: &str, port: u16, key: &HostKey) -> Result<KnownKey, KnownHostsError> {
            if self.quebrado {
                return Err(KnownHostsError);
            }
            Ok(match lock(&self.chaves).get(&(host.to_owned(), port)) {
                None => KnownKey::Unknown,
                Some(k) if k == key => KnownKey::Trusted,
                Some(_) => KnownKey::Changed,
            })
        }
        fn trust(&self, host: &str, port: u16, key: &HostKey) -> Result<(), KnownHostsError> {
            if self.quebrado {
                return Err(KnownHostsError);
            }
            let mut chaves = lock(&self.chaves);
            if chaves.contains_key(&(host.to_owned(), port)) {
                return Err(KnownHostsError);
            }
            chaves.insert((host.to_owned(), port), key.clone());
            Ok(())
        }
    }

    /// Pergunta falsa: conta as perguntas e responde sempre igual (ou nunca).
    #[derive(Clone)]
    struct Pergunta {
        resposta: Option<bool>,
        perguntas: Arc<AtomicUsize>,
        /// Antes de responder, grava esta chave no registro (corrida com outra conexão).
        corrida: Option<(Registro, HostKey)>,
    }

    impl Pergunta {
        fn responde(resposta: bool) -> Self {
            Self {
                resposta: Some(resposta),
                perguntas: Arc::default(),
                corrida: None,
            }
        }
        fn nunca() -> Self {
            Self {
                resposta: None,
                ..Self::responde(false)
            }
        }
        fn vezes(&self) -> usize {
            self.perguntas.load(Ordering::SeqCst)
        }
    }

    impl HostKeyPrompt for Pergunta {
        async fn ask(&self, host: &str, port: u16, _: &HostKey) -> bool {
            self.perguntas.fetch_add(1, Ordering::SeqCst);
            if let Some((registro, outra)) = &self.corrida {
                registro.trust(host, port, outra).unwrap();
            }
            match self.resposta {
                Some(r) => r,
                None => std::future::pending().await,
            }
        }
    }

    const HOST: &str = "198.51.100.101";

    #[tokio::test]
    async fn chave_nova_aceita_e_gravada_e_depois_nao_pergunta_mais() {
        let registro = Registro::default();
        let pergunta = Pergunta::responde(true);
        let v = TofuVerifier::new(registro.clone(), pergunta.clone());

        assert_eq!(v.verify(HOST, 22, &chave("a")).await, Ok(()));
        assert_eq!(v.verify(HOST, 22, &chave("a")).await, Ok(()));
        assert_eq!(pergunta.vezes(), 1, "segunda conexão não pergunta");
        assert_eq!(registro.check(HOST, 22, &chave("a")), Ok(KnownKey::Trusted));
    }

    #[tokio::test]
    async fn chave_nova_recusada_nao_e_gravada() {
        let registro = Registro::default();
        let v = TofuVerifier::new(registro.clone(), Pergunta::responde(false));
        assert_eq!(
            v.verify(HOST, 22, &chave("a")).await,
            Err(HostKeyRejection::NotTrusted)
        );
        assert_eq!(registro.check(HOST, 22, &chave("a")), Ok(KnownKey::Unknown));
    }

    #[tokio::test]
    async fn chave_mudada_bloqueia_sem_perguntar() {
        let registro = Registro::default();
        registro.trust(HOST, 22, &chave("a")).unwrap();
        let pergunta = Pergunta::responde(true);
        let v = TofuVerifier::new(registro, pergunta.clone());

        assert_eq!(
            v.verify(HOST, 22, &chave("b")).await,
            Err(HostKeyRejection::Changed)
        );
        // Outro tipo de chave também é mudança (MITM trocando RSA por Ed25519).
        let outro_tipo = HostKey {
            algorithm: "ssh-rsa".into(),
            fingerprint: "SHA256:a".into(),
        };
        assert_eq!(
            v.verify(HOST, 22, &outro_tipo).await,
            Err(HostKeyRejection::Changed)
        );
        assert_eq!(
            pergunta.vezes(),
            0,
            "nunca oferece aceitar uma chave mudada"
        );
    }

    #[tokio::test]
    async fn porta_diferente_e_outro_registro() {
        let registro = Registro::default();
        registro.trust(HOST, 22, &chave("a")).unwrap();
        let v = TofuVerifier::new(registro, Pergunta::responde(true));
        assert_eq!(v.verify(HOST, 2222, &chave("b")).await, Ok(()));
    }

    #[tokio::test]
    async fn registro_com_falha_recusa_sem_perguntar() {
        let registro = Registro {
            quebrado: true,
            ..Registro::default()
        };
        let pergunta = Pergunta::responde(true);
        let v = TofuVerifier::new(registro, pergunta.clone());
        assert_eq!(
            v.verify(HOST, 22, &chave("a")).await,
            Err(HostKeyRejection::NotTrusted)
        );
        assert_eq!(pergunta.vezes(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn sem_resposta_no_prazo_recusa() {
        let registro = Registro::default();
        let v = TofuVerifier::new(registro.clone(), Pergunta::nunca())
            .with_decision_timeout(Duration::from_secs(5));
        assert_eq!(
            v.verify(HOST, 22, &chave("a")).await,
            Err(HostKeyRejection::NotTrusted)
        );
        assert_eq!(registro.check(HOST, 22, &chave("a")), Ok(KnownKey::Unknown));
    }

    #[tokio::test]
    async fn corrida_outra_conexao_gravou_chave_diferente_enquanto_o_usuario_decidia() {
        let registro = Registro::default();
        let pergunta = Pergunta {
            corrida: Some((registro.clone(), chave("outra"))),
            ..Pergunta::responde(true)
        };
        let v = TofuVerifier::new(registro, pergunta);
        assert_eq!(
            v.verify(HOST, 22, &chave("a")).await,
            Err(HostKeyRejection::Changed)
        );
    }

    #[tokio::test]
    async fn corrida_outra_conexao_gravou_a_mesma_chave() {
        let registro = Registro::default();
        let pergunta = Pergunta {
            corrida: Some((registro.clone(), chave("a"))),
            ..Pergunta::responde(true)
        };
        let v = TofuVerifier::new(registro, pergunta);
        assert_eq!(v.verify(HOST, 22, &chave("a")).await, Ok(()));
    }

    // ------------------------------------------------------- PendingPrompts

    #[tokio::test]
    async fn resposta_chega_a_quem_esperava() {
        let prompts = Arc::new(PendingPrompts::new());
        let mut p = prompts.register("main").unwrap();
        assert!(prompts.answer("main", p.id(), true));
        assert!(p.wait().await);
        drop(p);
        assert!(prompts.is_empty());
    }

    #[tokio::test]
    async fn outro_dono_nao_responde() {
        let prompts = Arc::new(PendingPrompts::new());
        let p = prompts.register("main").unwrap();
        assert!(!prompts.answer("outra", p.id(), true));
        assert_eq!(prompts.len(), 1, "a pergunta continua aberta para o dono");
    }

    #[tokio::test]
    async fn resposta_duplicada_ou_desconhecida_e_ignorada() {
        let prompts = Arc::new(PendingPrompts::new());
        let mut p = prompts.register("main").unwrap();
        assert!(prompts.answer("main", p.id(), false));
        assert!(!prompts.answer("main", p.id(), true));
        assert!(!p.wait().await);
        assert!(!prompts.answer("main", 9999, true));
    }

    #[tokio::test]
    async fn descartar_remove_e_resposta_tardia_e_ignorada() {
        let prompts = Arc::new(PendingPrompts::new());
        let p = prompts.register("main").unwrap();
        let id = p.id();
        drop(p); // conexão terminou
        assert!(prompts.is_empty());
        assert!(!prompts.answer("main", id, true));
    }

    #[tokio::test]
    async fn cancelar_do_dono_vira_recusa() {
        let prompts = Arc::new(PendingPrompts::new());
        let mut a = prompts.register("main").unwrap();
        let _b = prompts.register("outra").unwrap();
        assert_eq!(prompts.cancel_owned_by("main"), 1);
        assert!(!a.wait().await);
        assert_eq!(prompts.len(), 1);
    }

    #[tokio::test]
    async fn limite_de_perguntas_abertas() {
        let prompts = Arc::new(PendingPrompts::new());
        let abertas: Vec<_> = (0..MAX_PENDING)
            .map(|_| prompts.register("main").unwrap())
            .collect();
        assert!(prompts.register("main").is_none());
        drop(abertas);
        assert!(prompts.register("main").is_some());
    }

    #[test]
    fn ids_nao_se_repetem() {
        let prompts = Arc::new(PendingPrompts::new());
        let a = prompts.register("main").unwrap().id();
        let b = prompts.register("main").unwrap().id();
        assert_ne!(a, b);
    }
}

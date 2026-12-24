//! Comando IPC do Telnet (ADR-0004). Só traduz IPC ⇄ core/store.
//!
//! O equipamento pede o login no terminal. O usuário digita, ou a aba entra com o login lembrado
//! no host: aí [`session_send_login`] digita por ele, e a senha vai do cofre direto para a sessão, sem passar
//! pela UI. A conexão é em **texto puro**; a UI mostra o aviso na aba. Nunca é escolhida sozinha
//! no lugar do SSH.

use std::sync::Arc;

use rumvex_core::session::{SessionId, SessionManager};
use rumvex_core::transport::MAX_WRITE;
use rumvex_core::transport::telnet::{TelnetOptions, TelnetTransport};
use rumvex_store::{Host, Id, Protocol, SecretString, Store};
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{State, Webview};
use zeroize::Zeroizing;

use super::error::{CommandError, ErrorKind};
use super::history::HistoryHub;
use super::remote::{NameEvent, open_session, session_sink, validate_address, validate_port};
use super::session::{ChannelSink, ExitInfo, validate_size};
use crate::state::{ConnectSlots, PageGenerations, StoreState, TelnetSessions, blocking};

const DEFAULT_PORT: u16 = 23;

/// Pedido de conexão.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenTelnetRequest {
    pub address: String,
    /// Padrão 23.
    pub port: Option<u16>,
    pub cols: u16,
    pub rows: u16,
}

/// Sessão Telnet aberta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedTelnet {
    pub session_id: SessionId,
    pub address: String,
    pub port: u16,
    pub host_id: Option<Id>,
    pub description: Option<String>,
    /// Conectou, mas não deu para salvar o host (banco com falha).
    pub save_failed: bool,
}

/// Garante o host na árvore e marca o acesso (Recentes).
fn remember(store: &Store, address: &str, port: u16) -> Result<Host, CommandError> {
    let host = store.ensure_host(address, port, Protocol::Telnet)?;
    store.mark_host_used(host.id)?;
    Ok(store.host(host.id)?)
}

/// Conecta por Telnet e abre a sessão.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn session_open_telnet(
    request: OpenTelnetRequest,
    on_output: Channel<InvokeResponseBody>,
    on_exit: Channel<ExitInfo>,
    on_event: Channel<NameEvent>,
    webview: Webview,
    sessions: State<'_, SessionManager>,
    store: State<'_, StoreState>,
    pages: State<'_, PageGenerations>,
    slots: State<'_, ConnectSlots>,
    telnet: State<'_, TelnetSessions>,
    history: State<'_, HistoryHub>,
) -> Result<OpenedTelnet, CommandError> {
    let owner = webview.label().to_owned();
    let generation = pages.current(&owner);
    validate_size(request.cols, request.rows)?;
    let port = validate_port(request.port, DEFAULT_PORT)?;
    let address = validate_address(&request.address)?;
    // Antes de conectar: não abrir uma conexão que seria recusada.
    sessions.ensure_capacity()?;
    let _slot = slots.try_acquire()?;

    let mut options = TelnetOptions::new(address.clone());
    options.port = port;
    options.cols = request.cols;
    options.rows = request.rows;
    let (transport, events) = TelnetTransport::connect(options).await?;

    // Conectou: salva o host. Banco com falha não impede o acesso.
    let saved = match store.get() {
        Ok(store) => {
            let (db, address) = (Arc::clone(&store), address.clone());
            blocking(move || remember(&db, &address, port))
                .await
                .ok()
                .map(|host| (store, host))
        }
        Err(_) => None,
    };
    let typed = Arc::default();
    let sink = session_sink(
        ChannelSink {
            output: on_output,
            exit: on_exit,
        },
        saved.as_ref().map(|(store, h)| (Arc::clone(store), h.id)),
        &typed,
        &history,
        false,
        move |event| {
            let _ = on_event.send(event);
        },
    );
    let session_id = open_session(
        &sessions,
        &pages,
        (&owner, generation),
        Box::new(transport),
        events,
        sink,
        typed,
    )?;
    telnet.add(session_id, &sessions);
    let host = saved.map(|(_, host)| host);
    Ok(OpenedTelnet {
        session_id,
        address,
        port,
        host_id: host.as_ref().map(|h| h.id),
        save_failed: host.is_none(),
        description: host.and_then(|h| h.description),
    })
}

/// Parte de um login salvo que o usuário mandou digitar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoginField {
    Username,
    Password,
    Enable,
}

/// O valor e Enter. Recusa caractere de controle: uma quebra de linha no meio viraria dois
/// comandos no equipamento.
fn login_line(value: &str) -> Result<Zeroizing<Vec<u8>>, CommandError> {
    if value.is_empty() || value.len() >= MAX_WRITE || value.chars().any(char::is_control) {
        return Err(CommandError::new(
            ErrorKind::InvalidInput,
            "o login salvo está vazio ou tem caractere que não dá para digitar",
        ));
    }
    let mut line = Zeroizing::new(Vec::with_capacity(value.len() + 1));
    line.extend_from_slice(value.as_bytes());
    line.push(b'\r');
    Ok(line)
}

fn saved_secret(secret: Option<SecretString>) -> Result<Zeroizing<String>, CommandError> {
    secret
        .map(|s| Zeroizing::new(s.expose().to_owned()))
        .ok_or_else(|| CommandError::new(ErrorKind::LoginRequired, "essa senha não está salva"))
}

/// Digita na sessão Telnet o usuário, a senha ou a senha do `enable` de um login salvo. Só vale
/// para sessão Telnet desta janela. Um pedido = um envio: nunca repete sozinho.
#[tauri::command]
pub async fn session_send_login(
    session_id: SessionId,
    credential_id: Id,
    field: LoginField,
    webview: Webview,
    sessions: State<'_, SessionManager>,
    telnet: State<'_, TelnetSessions>,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    if !telnet.contains(session_id) {
        return Err(CommandError::new(
            ErrorKind::NotFound,
            "sessão não encontrada",
        ));
    }
    let store = store.get()?;
    let line = blocking(move || {
        let credential = store.credential(credential_id)?;
        if !credential.telnet {
            return Err(CommandError::new(
                ErrorKind::InvalidInput,
                "esse login não está liberado para Telnet",
            ));
        }
        let value = match field {
            LoginField::Username => Zeroizing::new(credential.username),
            LoginField::Password => saved_secret(store.credential_password(credential_id)?)?,
            LoginField::Enable => saved_secret(store.credential_enable(credential_id)?)?,
        };
        login_line(&value)
    })
    .await?;
    Ok(sessions.write(webview.label(), session_id, &line)?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::super::ssh::SshEvent;
    use super::*;
    use rumvex_store::MemorySecretStore;

    #[test]
    fn pedido_nao_aceita_senha_nem_campo_extra() {
        let json = r#"{"address":"192.0.2.1","cols":80,"rows":24,"password":"x"}"#;
        assert!(serde_json::from_str::<OpenTelnetRequest>(json).is_err());
        let ok = r#"{"address":"192.0.2.1","port":null,"cols":80,"rows":24}"#;
        let pedido: OpenTelnetRequest = serde_json::from_str(ok).unwrap();
        assert_eq!(validate_port(pedido.port, DEFAULT_PORT).unwrap(), 23);
    }

    #[test]
    fn login_vira_uma_linha_e_nunca_duas() {
        assert_eq!(login_line("S3nha#").unwrap().as_slice(), b"S3nha#\r");
        for ruim in ["", "a\rb", "a\nshow run", "a\u{3}", "\u{1b}[A"] {
            assert!(login_line(ruim).is_err(), "{ruim:?}");
        }
        assert!(login_line(&"a".repeat(MAX_WRITE)).is_err());
        assert!(saved_secret(None).is_err());
        let campo: LoginField = serde_json::from_str(r#""enable""#).unwrap();
        assert_eq!(campo, LoginField::Enable);
        assert!(serde_json::from_str::<LoginField>(r#""shell""#).is_err());
    }

    #[test]
    fn so_sessao_telnet_recebe_login() {
        let telnet = TelnetSessions::default();
        let sessions = SessionManager::new();
        telnet.add(7, &sessions);
        assert!(telnet.contains(7) && !telnet.contains(8));
        // Sessão 7 já encerrada: sai ao abrir a próxima.
        telnet.add(9, &sessions);
        assert!(!telnet.contains(7) && telnet.contains(9));
    }

    #[test]
    fn lembrar_cria_host_telnet_separado_do_ssh_e_marca_o_acesso() {
        let s = Store::open_in_memory(Box::new(MemorySecretStore::new())).unwrap();
        let ssh = s.ensure_host("192.0.2.1", 22, Protocol::Ssh).unwrap();
        let h = remember(&s, "192.0.2.1", 23).unwrap();
        assert_ne!(h.id, ssh.id);
        assert_eq!(h.protocol, Protocol::Telnet);
        assert!(h.last_used_at.is_some());
        assert_eq!(remember(&s, "192.0.2.1", 23).unwrap().id, h.id);
    }

    #[test]
    fn eventos_tem_o_mesmo_formato_do_ssh() {
        for event in [
            NameEvent::Detected { name: "A-1".into() },
            NameEvent::Needed { suggestion: None },
            NameEvent::Differs {
                saved: "A".into(),
                detected: "B".into(),
            },
            NameEvent::History {
                status: super::super::history::HistoryStatusInfo::Recording,
            },
        ] {
            assert_eq!(
                serde_json::to_string(&event).unwrap(),
                serde_json::to_string(&SshEvent::from(event)).unwrap()
            );
        }
    }
}

//! Comandos IPC das sessões de terminal (ADR-0002). Só traduz IPC ⇄ `rumvex-core`.
//!
//! - Saída: lotes de bytes crus por `Channel<InvokeResponseBody>` (`Raw` → `ArrayBuffer` no JS).
//! - Fim: `Channel<ExitInfo>` separado, para o front não precisar adivinhar o tipo da mensagem.
//! - Entrada: `invoke` com texto; tamanho e dimensões validados aqui (não confiamos no front).
//!
//! - Dono: cada sessão pertence à webview que a abriu (`webview.label()`). Outra webview
//!   recebe `notFound`; recarregar a página encerra as sessões dela (ver `lib.rs`).
//!
//! Nada do que é digitado ou lido vai para log; erros para a UI são genéricos.

use std::sync::Arc;

use rumvex_core::session::{OutputSink, SessionEnd, SessionId, SessionManager};
use rumvex_core::transport::{LocalPtyTransport, LocalShell, MAX_WRITE, TransportError};

use super::error::{CommandError, ErrorKind};
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{State, Webview};

/// Maior largura aceita (colunas).
pub const MAX_COLS: u16 = 1000;
/// Maior altura aceita (linhas).
pub const MAX_ROWS: u16 = 500;

/// Shells que a UI pode pedir. Lista fechada; o executável é resolvido no core.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShellKind {
    Powershell,
    Cmd,
    Wsl,
    /// Shell do usuário no Linux.
    System,
}

impl From<ShellKind> for LocalShell {
    fn from(kind: ShellKind) -> Self {
        match kind {
            ShellKind::Powershell => Self::PowerShell,
            ShellKind::Cmd => Self::Cmd,
            ShellKind::Wsl => Self::Wsl,
            ShellKind::System => Self::System,
        }
    }
}

/// Aviso de fim de sessão enviado ao front.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExitInfo {
    pub code: Option<u32>,
    /// A conexão caiu (rede/VPN/keepalive). Sempre `false` no shell local.
    pub connection_lost: bool,
}

fn invalid_size() -> CommandError {
    CommandError::new(
        ErrorKind::InvalidSize,
        format!("tamanho do terminal inválido (1–{MAX_COLS} colunas, 1–{MAX_ROWS} linhas)"),
    )
}

pub(crate) fn validate_size(cols: u16, rows: u16) -> Result<(), CommandError> {
    if (1..=MAX_COLS).contains(&cols) && (1..=MAX_ROWS).contains(&rows) {
        Ok(())
    } else {
        Err(invalid_size())
    }
}

fn validate_write(data: &str) -> Result<(), CommandError> {
    if data.len() > MAX_WRITE {
        Err(TransportError::TooLarge { max: MAX_WRITE }.into())
    } else {
        Ok(())
    }
}

/// Entrega lotes e fim de uma sessão aos `Channel`s do front.
pub(crate) struct ChannelSink {
    pub(crate) output: Channel<InvokeResponseBody>,
    pub(crate) exit: Channel<ExitInfo>,
}

impl OutputSink for ChannelSink {
    fn output(&self, bytes: Vec<u8>) {
        // Erro = webview indisponível. Recarregar a página ou sair do app encerra a sessão.
        let _ = self.output.send(InvokeResponseBody::Raw(bytes));
    }

    fn exited(&self, end: SessionEnd) {
        let _ = self.exit.send(ExitInfo {
            code: end.code,
            connection_lost: end.connection_lost,
        });
    }
}

/// Abre um shell local e devolve o id da sessão.
#[tauri::command]
pub async fn session_open_local(
    shell: ShellKind,
    cols: u16,
    rows: u16,
    on_output: Channel<InvokeResponseBody>,
    on_exit: Channel<ExitInfo>,
    webview: Webview,
    sessions: State<'_, SessionManager>,
) -> Result<SessionId, CommandError> {
    validate_size(cols, rows)?;
    // Antes de criar o processo: não abrir um shell que seria recusado.
    sessions.ensure_capacity()?;
    // Criar o processo bloqueia; não ocupa uma thread do runtime async.
    let (transport, events) = tauri::async_runtime::spawn_blocking(move || {
        LocalPtyTransport::spawn(shell.into(), cols, rows)
    })
    .await
    .map_err(|_| CommandError::internal())??;
    let sink = Arc::new(ChannelSink {
        output: on_output,
        exit: on_exit,
    });
    Ok(sessions.open(webview.label(), Box::new(transport), events, sink)?)
}

/// Envia texto digitado/colado (até `MAX_WRITE` bytes por chamada).
///
/// O limite vale depois que o Tauri desserializa o texto: o Tauri 2 não limita o
/// tamanho por comando (registrado no threat model).
#[tauri::command]
pub fn session_write(
    id: SessionId,
    data: String,
    webview: Webview,
    sessions: State<'_, SessionManager>,
) -> Result<(), CommandError> {
    validate_write(&data)?;
    Ok(sessions.write(webview.label(), id, data.as_bytes())?)
}

/// Informa o novo tamanho do terminal.
#[tauri::command]
pub fn session_resize(
    id: SessionId,
    cols: u16,
    rows: u16,
    webview: Webview,
    sessions: State<'_, SessionManager>,
) -> Result<(), CommandError> {
    validate_size(cols, rows)?;
    Ok(sessions.resize(webview.label(), id, cols, rows)?)
}

/// Encerra a sessão. Idempotente.
#[tauri::command]
pub fn session_close(
    id: SessionId,
    webview: Webview,
    sessions: State<'_, SessionManager>,
) -> Result<(), CommandError> {
    Ok(sessions.close(webview.label(), id)?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn tamanho_valido_e_invalido() {
        assert!(validate_size(80, 24).is_ok());
        assert!(validate_size(1, 1).is_ok());
        assert!(validate_size(MAX_COLS, MAX_ROWS).is_ok());
        for (cols, rows) in [(0, 24), (80, 0), (MAX_COLS + 1, 24), (80, MAX_ROWS + 1)] {
            assert_eq!(
                validate_size(cols, rows).unwrap_err().kind,
                ErrorKind::InvalidSize,
                "{cols}x{rows}"
            );
        }
    }

    #[test]
    fn write_acima_do_limite_e_recusado_antes_do_core() {
        assert!(validate_write(&"a".repeat(MAX_WRITE)).is_ok());
        let erro = validate_write(&"a".repeat(MAX_WRITE + 1)).unwrap_err();
        assert_eq!(erro.kind, ErrorKind::TooLarge);
    }

    #[test]
    fn limite_conta_bytes_e_nao_caracteres() {
        // "ç" tem 2 bytes em UTF-8.
        let texto = "ç".repeat(MAX_WRITE / 2 + 1);
        assert_eq!(
            validate_write(&texto).unwrap_err().kind,
            ErrorKind::TooLarge
        );
    }

    #[test]
    fn shell_kind_aceita_so_a_lista_fechada() {
        let ok: ShellKind = serde_json::from_str(r#""powershell""#).unwrap();
        assert_eq!(ok, ShellKind::Powershell);
        let wsl: ShellKind = serde_json::from_str(r#""wsl""#).unwrap();
        assert_eq!(wsl, ShellKind::Wsl);
        assert!(serde_json::from_str::<ShellKind>(r#""wsl.exe""#).is_err());
        assert!(serde_json::from_str::<ShellKind>(r#""WSL""#).is_err());
        assert!(serde_json::from_str::<ShellKind>(r#""C:\\Windows\\evil.exe""#).is_err());
        assert!(serde_json::from_str::<ShellKind>(r#""bash""#).is_err());
    }

    #[test]
    fn sink_entrega_bytes_crus_e_fim_em_json() {
        let recebidos: Arc<Mutex<Vec<InvokeResponseBody>>> = Arc::default();
        let saida = Arc::clone(&recebidos);
        let fim = Arc::clone(&recebidos);
        let sink = ChannelSink {
            output: Channel::new(move |body| {
                saida.lock().unwrap().push(body);
                Ok(())
            }),
            exit: Channel::new(move |body| {
                fim.lock().unwrap().push(body);
                Ok(())
            }),
        };

        sink.output(b"show run".to_vec());
        sink.exited(SessionEnd {
            code: Some(0),
            connection_lost: false,
        });

        let recebidos = recebidos.lock().unwrap();
        assert!(matches!(&recebidos[0], InvokeResponseBody::Raw(b) if b == b"show run"));
        assert!(
            matches!(&recebidos[1], InvokeResponseBody::Json(j) if j == r#"{"code":0,"connectionLost":false}"#)
        );
    }
}

//! Comandos IPC do console serial (ADR-0007). Só traduzem IPC ⇄ core.
//!
//! Serial não tem rede, host salvo nem login no app: o equipamento pede usuário/senha na própria
//! linha. Por isso não há detecção de nome nem histórico ligado a host aqui (sessão sem host). A
//! conexão é em **texto puro**; a UI mostra o aviso na aba.

use std::sync::Arc;

use rumvex_core::session::{SessionId, SessionManager};
use rumvex_core::transport::serial::{SerialOptions, SerialTransport, available_ports};
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{State, Webview};

use super::error::{CommandError, ErrorKind};
use super::history::HistoryHub;
use super::remote::{open_session, session_sink};
use super::session::{ChannelSink, ExitInfo, validate_size};
use crate::state::{ConnectSlots, PageGenerations, blocking};

/// Menor e maior velocidade aceitas (bps). Fora disso quase sempre é engano de digitação.
const MIN_BAUD: u32 = 50;
const MAX_BAUD: u32 = 4_000_000;
/// Maior tamanho do caminho da porta (COM3, /dev/serial/by-id/...).
const MAX_PATH: usize = 255;

/// Pedido de conexão serial.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenSerialRequest {
    /// Caminho da porta: `COM3`, `/dev/ttyUSB0`.
    pub path: String,
    /// Velocidade em bps (ex.: 9600, 115200).
    pub baud: u32,
    pub cols: u16,
    pub rows: u16,
}

/// Sessão serial aberta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedSerial {
    pub session_id: SessionId,
    pub path: String,
    pub baud: u32,
}

/// Uma porta serial para a UI listar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SerialPortInfo {
    pub name: String,
    pub description: Option<String>,
}

fn validate_path(path: &str) -> Result<String, CommandError> {
    let path = path.trim();
    if path.is_empty() || path.len() > MAX_PATH || path.chars().any(char::is_control) {
        return Err(CommandError::invalid("porta serial"));
    }
    Ok(path.to_owned())
}

fn validate_baud(baud: u32) -> Result<u32, CommandError> {
    if !(MIN_BAUD..=MAX_BAUD).contains(&baud) {
        return Err(CommandError::invalid("velocidade"));
    }
    Ok(baud)
}

/// Lista as portas seriais disponíveis no sistema. Consulta rápida, mas de I/O: roda fora do
/// runtime async.
#[tauri::command]
pub async fn serial_list_ports() -> Result<Vec<SerialPortInfo>, CommandError> {
    blocking(|| {
        Ok(available_ports()
            .into_iter()
            .map(|p| SerialPortInfo {
                name: p.name,
                description: p.description,
            })
            .collect::<Vec<SerialPortInfo>>())
    })
    .await
}

/// Abre o console serial e inicia a sessão.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn session_open_serial(
    request: OpenSerialRequest,
    on_output: Channel<InvokeResponseBody>,
    on_exit: Channel<ExitInfo>,
    webview: Webview,
    sessions: State<'_, SessionManager>,
    pages: State<'_, PageGenerations>,
    slots: State<'_, ConnectSlots>,
    history: State<'_, HistoryHub>,
) -> Result<OpenedSerial, CommandError> {
    let owner = webview.label().to_owned();
    let generation = pages.current(&owner);
    validate_size(request.cols, request.rows)?;
    let path = validate_path(&request.path)?;
    let baud = validate_baud(request.baud)?;
    // Antes de abrir: não criar uma sessão que seria recusada pelo limite.
    sessions.ensure_capacity()?;
    let _slot = slots.try_acquire()?;

    let mut options = SerialOptions::new(path.clone());
    options.baud = baud;
    // Abrir a porta bloqueia (I/O de sistema): fora do runtime async.
    let (transport, events) =
        blocking(move || SerialTransport::connect(options).map_err(serial_error)).await?;

    // Sem host: `session_sink` com `None` entrega direto ao front, sem histórico nem detecção.
    let typed = Arc::default();
    let sink = session_sink(
        ChannelSink {
            output: on_output,
            exit: on_exit,
        },
        None,
        &typed,
        &history,
        false,
        |_| {},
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
    Ok(OpenedSerial {
        session_id,
        path,
        baud,
    })
}

/// Erro de abertura da porta → categoria para a UI, sem vazar texto interno.
fn serial_error(e: rumvex_core::transport::serial::SerialConnectError) -> CommandError {
    use rumvex_core::transport::serial::SerialConnectError as E;
    let kind = match e {
        E::NotFound => ErrorKind::NotFound,
        E::InUse => ErrorKind::Busy,
        E::InvalidSettings => ErrorKind::InvalidInput,
        E::OpenFailed => ErrorKind::OpenFailed,
    };
    CommandError::new(kind, e.to_string())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn pedido_nao_aceita_campo_extra() {
        let json = r#"{"path":"COM3","baud":9600,"cols":80,"rows":24,"x":1}"#;
        assert!(serde_json::from_str::<OpenSerialRequest>(json).is_err());
        let ok = r#"{"path":"COM3","baud":9600,"cols":80,"rows":24}"#;
        let pedido: OpenSerialRequest = serde_json::from_str(ok).unwrap();
        assert_eq!(pedido.baud, 9600);
    }

    #[test]
    fn caminho_recusa_vazio_e_caractere_de_controle() {
        assert_eq!(validate_path("  COM3 ").unwrap(), "COM3");
        assert_eq!(validate_path("/dev/ttyUSB0").unwrap(), "/dev/ttyUSB0");
        for ruim in ["", "   ", "COM\u{3}3", "porta\ncom"] {
            assert!(validate_path(ruim).is_err(), "{ruim:?}");
        }
        assert!(validate_path(&"C".repeat(MAX_PATH + 1)).is_err());
    }

    #[test]
    fn velocidade_fica_na_faixa() {
        for ok in [MIN_BAUD, 9600, 115_200, MAX_BAUD] {
            assert_eq!(validate_baud(ok).unwrap(), ok);
        }
        for ruim in [0, 49, MAX_BAUD + 1] {
            assert!(validate_baud(ruim).is_err(), "{ruim}");
        }
    }

    #[test]
    fn erros_de_abertura_viram_categorias() {
        use rumvex_core::transport::serial::SerialConnectError as E;
        let casos = [
            (E::NotFound, ErrorKind::NotFound),
            (E::InUse, ErrorKind::Busy),
            (E::InvalidSettings, ErrorKind::InvalidInput),
            (E::OpenFailed, ErrorKind::OpenFailed),
        ];
        for (erro, esperado) in casos {
            assert_eq!(serial_error(erro).kind, esperado);
        }
    }
}

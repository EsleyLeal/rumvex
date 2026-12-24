//! Console serial (porta COM / `/dev/tty*`), usando a crate `serialport`.
//!
//! **Texto puro, sem rede:** o serial fala por cabo com um equipamento ligado na máquina. Não
//! abre socket nem porta de rede. Como o Telnet, o que é digitado (inclusive senha) passa sem
//! criptografia pela linha — a UI mostra o aviso na aba.
//!
//! A crate `serialport` é bloqueante, então cada sessão usa duas threads, como o PTY local:
//! - **leitora**: lê a porta num laço com tempo de espera curto e emite `Output`; ao fim emite
//!   `Exited`, antecedido de `ConnectionLost` se a leitura falhou (cabo removido) e não foi
//!   `close`;
//! - **escritora**: envia o que foi digitado, de uma fila limitada.
//!
//! `close` levanta uma flag: a leitora a consulta a cada volta e encerra. Não há login aqui: o
//! equipamento pede usuário/senha na própria linha. Nada do que passa pela sessão vai para log.

use std::io::{ErrorKind, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc as std_mpsc;
use std::thread;
use std::time::Duration;

use serialport::{SerialPort, SerialPortType};
use thiserror::Error;
use tokio::sync::mpsc;

use super::{Transport, TransportError, TransportEvent};

/// Maior bloco aceito por `write`. Colagens maiores devem ser fatiadas por quem chama.
pub const MAX_WRITE: usize = 64 * 1024;
/// Capacidade da fila de comandos. Cheia = `write` devolve `Busy`.
const COMMAND_CAPACITY: usize = 64;
/// Capacidade do canal de eventos. Cheio = a leitora espera (backpressure).
const EVENT_CAPACITY: usize = 256;
/// Tamanho do buffer de leitura da porta.
const READ_BUF: usize = 16 * 1024;
/// Quanto a leitura espera por dados antes de voltar (para a leitora checar `close`).
const READ_POLL: Duration = Duration::from_millis(150);

/// Destino e opções da conexão serial. Os ajustes finos (bits de dados, paridade, parada,
/// controle de fluxo) ficam nos padrões da biblioteca: 8 bits, sem paridade, 1 stop, sem fluxo —
/// o que serve para a quase totalidade dos equipamentos de rede.
#[derive(Debug, Clone)]
pub struct SerialOptions {
    /// Caminho da porta: `COM3` no Windows, `/dev/ttyUSB0` no Linux.
    pub path: String,
    /// Velocidade em bits por segundo (ex.: 9600, 115200).
    pub baud: u32,
}

impl SerialOptions {
    /// Opções com a velocidade mais comum em console de rede (9600).
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            baud: 9600,
        }
    }
}

/// Falhas ao abrir a porta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SerialConnectError {
    #[error("a porta serial não existe ou foi removida")]
    NotFound,
    #[error("a porta serial já está em uso por outro programa")]
    InUse,
    #[error("ajustes da porta serial inválidos")]
    InvalidSettings,
    #[error("não foi possível abrir a porta serial")]
    OpenFailed,
}

/// Uma porta serial disponível no sistema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialPortEntry {
    /// Nome da porta: `COM3`, `/dev/ttyUSB0`.
    pub name: String,
    /// Descrição amigável, quando o sistema fornece (ex.: produto/fabricante do USB).
    pub description: Option<String>,
}

/// Lista as portas seriais do sistema, em ordem de nome. Erro ao consultar vira lista vazia: a
/// UI deixa o usuário digitar o caminho à mão.
pub fn available_ports() -> Vec<SerialPortEntry> {
    let mut ports: Vec<SerialPortEntry> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|p| SerialPortEntry {
            name: p.port_name,
            description: describe(&p.port_type),
        })
        .collect();
    ports.sort_by(|a, b| a.name.cmp(&b.name));
    ports
}

/// Descrição amigável a partir do tipo da porta. Só o USB costuma trazer texto útil.
fn describe(kind: &SerialPortType) -> Option<String> {
    match kind {
        SerialPortType::UsbPort(info) => {
            let product = info.product.clone().filter(|s| !s.trim().is_empty());
            let manufacturer = info.manufacturer.clone().filter(|s| !s.trim().is_empty());
            match (product, manufacturer) {
                (Some(p), Some(m)) if p != m => Some(format!("{p} ({m})")),
                (Some(p), _) => Some(p),
                (None, Some(m)) => Some(m),
                (None, None) => None,
            }
        }
        _ => None,
    }
}

enum Command {
    Write(Vec<u8>),
}

/// Sessão serial aberta. Descartar o handle encerra a sessão.
pub struct SerialTransport {
    commands: std_mpsc::SyncSender<Command>,
    closed: Arc<AtomicBool>,
}

impl std::fmt::Debug for SerialTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SerialTransport").finish_non_exhaustive()
    }
}

impl SerialTransport {
    /// Abre a porta e devolve o handle e o canal de eventos. Bloqueia ao abrir (I/O de sistema):
    /// chame de uma thread de bloqueio, não do runtime async.
    pub fn connect(
        options: SerialOptions,
    ) -> Result<(Self, mpsc::Receiver<TransportEvent>), SerialConnectError> {
        let read_port = serialport::new(&options.path, options.baud)
            .timeout(READ_POLL)
            .open()
            .map_err(open_err)?;
        // Um clone para a escritora: a leitora fica bloqueada na leitura e não pode compartilhar.
        let write_port = read_port.try_clone().map_err(open_err)?;

        let closed = Arc::new(AtomicBool::new(false));
        let (cmd_tx, cmd_rx) = std_mpsc::sync_channel::<Command>(COMMAND_CAPACITY);
        let (event_tx, event_rx) = mpsc::channel(EVENT_CAPACITY);

        spawn_reader(read_port, event_tx, Arc::clone(&closed))?;
        spawn_writer(write_port, cmd_rx, Arc::clone(&closed))?;

        Ok((
            Self {
                commands: cmd_tx,
                closed,
            },
            event_rx,
        ))
    }
}

/// Leitora: repassa a saída até `close` ou falha de leitura (cabo removido).
fn spawn_reader(
    mut port: Box<dyn SerialPort>,
    events: mpsc::Sender<TransportEvent>,
    closed: Arc<AtomicBool>,
) -> Result<(), SerialConnectError> {
    thread::Builder::new()
        .name("serial-read".into())
        .spawn(move || {
            let mut buf = vec![0u8; READ_BUF];
            let mut lost = false;
            loop {
                if closed.load(Ordering::SeqCst) {
                    break;
                }
                match port.read(&mut buf) {
                    Ok(0) => continue,
                    Ok(n) => {
                        if events
                            .blocking_send(TransportEvent::Output(buf[..n].to_vec()))
                            .is_err()
                        {
                            // Ninguém mais consome: encerra sem mais eventos.
                            return;
                        }
                    }
                    // Sem dados dentro do tempo de espera: volta para checar `close`.
                    Err(e) if e.kind() == ErrorKind::TimedOut => continue,
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    // Porta sumiu (cabo/adaptador removido) ou outra falha de I/O.
                    Err(_) => {
                        lost = true;
                        break;
                    }
                }
            }
            if lost && !closed.load(Ordering::SeqCst) {
                let _ = events.blocking_send(TransportEvent::ConnectionLost);
            }
            let _ = events.blocking_send(TransportEvent::Exited(None));
        })
        .map(|_| ())
        .map_err(|_| SerialConnectError::OpenFailed)
}

/// Escritora: envia o que foi digitado até `close` ou o handle ser descartado.
fn spawn_writer(
    mut port: Box<dyn SerialPort>,
    commands: std_mpsc::Receiver<Command>,
    closed: Arc<AtomicBool>,
) -> Result<(), SerialConnectError> {
    thread::Builder::new()
        .name("serial-write".into())
        .spawn(move || {
            for command in commands {
                if closed.load(Ordering::SeqCst) {
                    break;
                }
                match command {
                    Command::Write(data) => {
                        if port.write_all(&data).and_then(|()| port.flush()).is_err() {
                            break;
                        }
                    }
                }
            }
        })
        .map(|_| ())
        .map_err(|_| SerialConnectError::OpenFailed)
}

impl Transport for SerialTransport {
    fn write(&self, data: &[u8]) -> Result<(), TransportError> {
        if data.len() > MAX_WRITE {
            return Err(TransportError::TooLarge { max: MAX_WRITE });
        }
        if data.is_empty() {
            return Ok(());
        }
        if self.closed.load(Ordering::SeqCst) {
            return Err(TransportError::Closed);
        }
        self.commands
            .try_send(Command::Write(data.to_vec()))
            .map_err(|e| match e {
                std_mpsc::TrySendError::Full(_) => TransportError::Busy,
                std_mpsc::TrySendError::Disconnected(_) => TransportError::Closed,
            })
    }

    /// Serial não tem tamanho de janela: no-op.
    fn resize(&self, _cols: u16, _rows: u16) -> Result<(), TransportError> {
        Ok(())
    }

    fn close(&self) -> Result<(), TransportError> {
        // Idempotente: a leitora encerra na próxima volta; a escritora, ao receber comando ou
        // quando o handle for descartado.
        self.closed.store(true, Ordering::SeqCst);
        Ok(())
    }
}

impl Drop for SerialTransport {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

/// Mapeia o erro da biblioteca para um erro tipado, sem vazar texto interno.
fn open_err(e: serialport::Error) -> SerialConnectError {
    use serialport::ErrorKind as K;
    match e.kind() {
        K::NoDevice => SerialConnectError::NotFound,
        K::InvalidInput => SerialConnectError::InvalidSettings,
        K::Io(ErrorKind::NotFound) => SerialConnectError::NotFound,
        K::Io(ErrorKind::PermissionDenied) => SerialConnectError::InUse,
        K::Io(_) | K::Unknown => SerialConnectError::OpenFailed,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use serialport::{Error as SpError, ErrorKind as SpKind, UsbPortInfo};

    #[test]
    fn opcoes_tem_velocidade_padrao_comum() {
        let o = SerialOptions::new("COM3");
        assert_eq!(o.path, "COM3");
        assert_eq!(o.baud, 9600);
    }

    #[test]
    fn descricao_usa_produto_e_fabricante_sem_repetir() {
        let usb = |product: Option<&str>, manufacturer: Option<&str>| {
            describe(&SerialPortType::UsbPort(UsbPortInfo {
                vid: 0,
                pid: 0,
                serial_number: None,
                manufacturer: manufacturer.map(str::to_owned),
                product: product.map(str::to_owned),
            }))
        };
        assert_eq!(
            usb(Some("USB Serial"), Some("FTDI")),
            Some("USB Serial (FTDI)".into())
        );
        assert_eq!(
            usb(Some("Prolific"), Some("Prolific")),
            Some("Prolific".into())
        );
        assert_eq!(usb(None, Some("FTDI")), Some("FTDI".into()));
        assert_eq!(usb(Some("  "), None), None);
        assert_eq!(describe(&SerialPortType::Unknown), None);
    }

    #[test]
    fn erro_de_abertura_vira_tipo_sem_vazar_texto() {
        let notfound = SpError::new(SpKind::NoDevice, "detalhe interno");
        assert_eq!(open_err(notfound), SerialConnectError::NotFound);
        let busy = SpError::new(SpKind::Io(ErrorKind::PermissionDenied), "x");
        assert_eq!(open_err(busy), SerialConnectError::InUse);
        let bad = SpError::new(SpKind::InvalidInput, "x");
        assert_eq!(open_err(bad), SerialConnectError::InvalidSettings);
        // A mensagem do Display é fixa, sem o texto interno.
        assert!(!SerialConnectError::NotFound.to_string().contains("detalhe"));
    }
}

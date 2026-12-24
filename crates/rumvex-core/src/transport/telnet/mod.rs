//! Cliente Telnet (ADR-0004). **Texto puro**: senha e saída passam sem criptografia, e não há
//! como conferir se o equipamento é quem diz ser. A UI precisa deixar isso visível.
//!
//! Não há login aqui: usuário e senha são pedidos pelo próprio equipamento, no terminal.
//!
//! Duas tasks tokio por sessão, como no SSH:
//! - **leitora**: lê o TCP, separa texto de comandos ([`protocol`]) e emite `Output`; no fim,
//!   `Exited`, antecedido de `ConnectionLost` se a conexão caiu (erro de rede sem `close`);
//! - **escritora**: envia o que foi digitado, o tamanho da janela e as respostas da negociação.
//!
//! `close` não passa pela fila: sinaliza as duas tasks direto. Nada do que passa pela sessão vai
//! para log.

mod protocol;

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use thiserror::Error;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::{mpsc, watch};

use super::{Transport, TransportError, TransportEvent};
use protocol::{Negotiator, encode_input, window_size};

/// Maior bloco aceito por `write`. Colagens maiores devem ser fatiadas por quem chama.
pub const MAX_WRITE: usize = 64 * 1024;
/// Capacidade da fila de comandos. Cheia = `write`/`resize` devolvem `Busy`.
const COMMAND_CAPACITY: usize = 64;
/// Capacidade do canal de eventos. Cheio = a leitora espera (backpressure até o TCP).
const EVENT_CAPACITY: usize = 256;
/// Respostas de negociação na fila. Cheia = a leitora espera (servidor que só pergunta e não lê).
const REPLY_CAPACITY: usize = 16;
const READ_BUFFER: usize = 16 * 1024;
/// Tempo máximo para encerrar o TCP e entregar o último evento.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// Destino e opções da conexão.
#[derive(Debug, Clone)]
pub struct TelnetOptions {
    /// Endereço (IP ou hostname) já validado por quem chama.
    pub host: String,
    pub port: u16,
    /// Tamanho inicial do terminal.
    pub cols: u16,
    pub rows: u16,
    pub connect_timeout: Duration,
}

impl TelnetOptions {
    /// Opções com porta 23, 80×24 e timeout de 10 s.
    pub fn new(host: impl Into<String>) -> Self {
        Self {
            host: host.into(),
            port: 23,
            cols: 80,
            rows: 24,
            connect_timeout: Duration::from_secs(10),
        }
    }
}

/// Falhas ao conectar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum TelnetConnectError {
    #[error("não foi possível alcançar o host")]
    Unreachable,
    #[error("conexão recusada pelo host")]
    Refused,
    #[error("tempo esgotado ao conectar")]
    Timeout,
}

enum Command {
    Write(Vec<u8>),
    Resize(u16, u16),
}

/// Da leitora para a escritora.
struct Reply {
    bytes: Vec<u8>,
    naws: Option<bool>,
}

/// Sessão Telnet aberta. Descartar o handle encerra a sessão.
pub struct TelnetTransport {
    commands: mpsc::Sender<Command>,
    shutdown: Arc<watch::Sender<bool>>,
    /// `close`/`Drop` foram chamados: fim pedido aqui, não queda da conexão.
    closed_here: Arc<AtomicBool>,
}

impl fmt::Debug for TelnetTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelnetTransport").finish_non_exhaustive()
    }
}

impl TelnetTransport {
    /// Abre o TCP. Precisa rodar dentro de um runtime tokio.
    ///
    /// A negociação é passiva: só respondemos ao que o servidor pede, então serve também para
    /// porta que fala texto simples.
    pub async fn connect(
        options: TelnetOptions,
    ) -> Result<(Self, mpsc::Receiver<TransportEvent>), TelnetConnectError> {
        let socket = tokio::time::timeout(
            options.connect_timeout,
            TcpStream::connect((options.host.as_str(), options.port)),
        )
        .await
        .map_err(|_| TelnetConnectError::Timeout)?
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::ConnectionRefused => TelnetConnectError::Refused,
            std::io::ErrorKind::TimedOut => TelnetConnectError::Timeout,
            _ => TelnetConnectError::Unreachable,
        })?;
        let _ = socket.set_nodelay(true);
        let (read, write) = socket.into_split();

        let (cmd_tx, cmd_rx) = mpsc::channel(COMMAND_CAPACITY);
        let (reply_tx, reply_rx) = mpsc::channel(REPLY_CAPACITY);
        let (event_tx, event_rx) = mpsc::channel(EVENT_CAPACITY);
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let shutdown_tx = Arc::new(shutdown_tx);
        let closed_here = Arc::new(AtomicBool::new(false));
        let write_failed = Arc::new(AtomicBool::new(false));

        tokio::spawn(reader(Reader {
            read,
            events: event_tx,
            replies: reply_tx,
            shutdown: shutdown_rx.clone(),
            stop_all: Arc::clone(&shutdown_tx),
            closed_here: Arc::clone(&closed_here),
            write_failed: Arc::clone(&write_failed),
        }));
        tokio::spawn(writer(Writer {
            write,
            commands: cmd_rx,
            replies: reply_rx,
            size: (options.cols.max(1), options.rows.max(1)),
            shutdown: shutdown_rx,
            stop_all: Arc::clone(&shutdown_tx),
            write_failed,
        }));

        Ok((
            Self {
                commands: cmd_tx,
                shutdown: shutdown_tx,
                closed_here,
            },
            event_rx,
        ))
    }

    fn enqueue(&self, cmd: Command) -> Result<(), TransportError> {
        if *self.shutdown.borrow() {
            return Err(TransportError::Closed);
        }
        self.commands.try_send(cmd).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => TransportError::Busy,
            mpsc::error::TrySendError::Closed(_) => TransportError::Closed,
        })
    }
}

impl Transport for TelnetTransport {
    fn write(&self, data: &[u8]) -> Result<(), TransportError> {
        if data.len() > MAX_WRITE {
            return Err(TransportError::TooLarge { max: MAX_WRITE });
        }
        if data.is_empty() {
            return Ok(());
        }
        self.enqueue(Command::Write(encode_input(data)))
    }

    /// Só chega ao equipamento se ele pediu o tamanho da janela (NAWS).
    fn resize(&self, cols: u16, rows: u16) -> Result<(), TransportError> {
        self.enqueue(Command::Resize(cols.max(1), rows.max(1)))
    }

    fn close(&self) -> Result<(), TransportError> {
        // Antes do sinal: a leitora consulta a flag depois de ver o shutdown.
        self.closed_here.store(true, Ordering::SeqCst);
        self.shutdown.send_replace(true);
        Ok(())
    }
}

impl Drop for TelnetTransport {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

struct Reader {
    read: OwnedReadHalf,
    events: mpsc::Sender<TransportEvent>,
    replies: mpsc::Sender<Reply>,
    shutdown: watch::Receiver<bool>,
    stop_all: Arc<watch::Sender<bool>>,
    closed_here: Arc<AtomicBool>,
    write_failed: Arc<AtomicBool>,
}

/// Lê até o fim e entrega os eventos. Emite `Exited` por último.
async fn reader(mut r: Reader) {
    let mut negotiator = Negotiator::new();
    let mut buffer = vec![0; READ_BUFFER];
    let mut lost = false;
    loop {
        let size = tokio::select! {
            _ = r.shutdown.wait_for(|closed| *closed) => break,
            size = r.read.read(&mut buffer) => size,
        };
        let size = match size {
            // O equipamento encerrou (logout, tempo ocioso): fim normal.
            Ok(0) => break,
            Ok(size) => size,
            Err(_) => {
                lost = true;
                break;
            }
        };
        let received = negotiator.receive(&buffer[..size]);
        // Quem consome pode ter parado de ler: o `close` não pode depender disso.
        let delivered = tokio::select! {
            _ = r.shutdown.wait_for(|closed| *closed) => false,
            ok = async {
                if (!received.reply.is_empty() || received.naws.is_some())
                    && r.replies
                        .send(Reply { bytes: received.reply, naws: received.naws })
                        .await
                        .is_err()
                {
                    return false;
                }
                received.data.is_empty()
                    || r.events.send(TransportEvent::Output(received.data)).await.is_ok()
            } => ok,
        };
        if !delivered {
            break;
        }
    }
    r.stop_all.send_replace(true);
    let lost =
        (lost || r.write_failed.load(Ordering::SeqCst)) && !r.closed_here.load(Ordering::SeqCst);
    let _ = tokio::time::timeout(CLOSE_TIMEOUT, async {
        if lost {
            r.events.send(TransportEvent::ConnectionLost).await?;
        }
        r.events.send(TransportEvent::Exited(None)).await
    })
    .await;
}

struct Writer {
    write: OwnedWriteHalf,
    commands: mpsc::Receiver<Command>,
    replies: mpsc::Receiver<Reply>,
    size: (u16, u16),
    shutdown: watch::Receiver<bool>,
    stop_all: Arc<watch::Sender<bool>>,
    write_failed: Arc<AtomicBool>,
}

/// Envia respostas e comandos; no fim encerra o TCP (com prazo). O `select!` sorteia entre as
/// filas prontas: servidor que inunda a negociação não deixa o teclado para trás.
async fn writer(mut w: Writer) {
    let mut naws = false;
    loop {
        let bytes = tokio::select! {
            _ = w.shutdown.wait_for(|closed| *closed) => break,
            Some(reply) = w.replies.recv() => {
                let mut bytes = reply.bytes;
                if let Some(enabled) = reply.naws {
                    naws = enabled;
                    if enabled {
                        bytes.extend(window_size(w.size.0, w.size.1));
                    }
                }
                bytes
            }
            command = w.commands.recv() => match command {
                Some(Command::Write(bytes)) => bytes,
                Some(Command::Resize(cols, rows)) => {
                    w.size = (cols, rows);
                    if !naws {
                        continue;
                    }
                    window_size(cols, rows)
                }
                None => break,
            },
        };
        // O servidor pode parar de ler para sempre: `close` interrompe.
        let sent = tokio::select! {
            _ = w.shutdown.wait_for(|closed| *closed) => break,
            result = w.write.write_all(&bytes) => result.is_ok(),
        };
        if !sent {
            w.write_failed.store(true, Ordering::SeqCst);
            break;
        }
    }
    w.stop_all.send_replace(true);
    let _ = tokio::time::timeout(CLOSE_TIMEOUT, w.write.shutdown()).await;
}

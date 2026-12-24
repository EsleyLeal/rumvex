//! Contrato comum dos protocolos de sessão (ADR-0002).
//!
//! Um transport é um *handle*: os métodos não bloqueiam, só enfileiram comandos
//! para threads/tasks internas. A saída chega por um `mpsc::Receiver<TransportEvent>`
//! devolvido pelo construtor de cada protocolo (o `connect` fica fora da trait).

mod local_pty;
pub mod serial;
pub mod ssh;
pub mod telnet;

pub use local_pty::{LocalPtyTransport, LocalShell, MAX_WRITE};

use std::fmt;

use thiserror::Error;

/// Evento de um transport, na ordem em que aconteceu.
///
/// `Debug` não mostra o conteúdo da saída (pode ter senha ecoada ou config de rede).
#[derive(Clone, PartialEq, Eq)]
pub enum TransportEvent {
    /// Bytes crus. O agrupamento em lotes é feito pela sessão, não aqui.
    Output(Vec<u8>),
    /// A conexão caiu (rede, VPN, keepalive sem resposta), e não por fim normal ou `close`.
    /// Vem logo antes do `Exited`. Só transports de rede emitem.
    ConnectionLost,
    /// Fim da sessão; sempre o último evento. `None` = código desconhecido.
    Exited(Option<u32>),
}

impl fmt::Debug for TransportEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Output(bytes) => write!(f, "Output(<{} bytes>)", bytes.len()),
            Self::ConnectionLost => f.write_str("ConnectionLost"),
            Self::Exited(code) => f.debug_tuple("Exited").field(code).finish(),
        }
    }
}

/// Erros comuns a todos os transports.
#[derive(Debug, Error)]
pub enum TransportError {
    /// A sessão já terminou; o comando não foi aceito.
    #[error("sessão encerrada")]
    Closed,
    /// Fila de comandos cheia; tente de novo em seguida.
    #[error("sessão ocupada, tente novamente")]
    Busy,
    /// Bloco maior que o permitido por chamada; fatie antes de enviar.
    #[error("bloco grande demais (máximo {max} bytes por envio)")]
    TooLarge { max: usize },
    /// Falha ao abrir a sessão (PTY, processo, threads).
    #[error("não foi possível iniciar a sessão: {0}")]
    Spawn(String),
    /// O tipo de sessão pedido não existe nesta plataforma.
    #[error("shell não suportado nesta plataforma")]
    Unsupported,
}

/// Handle de uma sessão aberta. Nenhum método bloqueia: só enfileiram.
pub trait Transport: Send + Sync {
    /// Envia bytes digitados/colados para o outro lado.
    fn write(&self, data: &[u8]) -> Result<(), TransportError>;
    /// Informa o novo tamanho do terminal (colunas × linhas).
    fn resize(&self, cols: u16, rows: u16) -> Result<(), TransportError>;
    /// Encerra a sessão. Idempotente: chamar de novo devolve `Ok`.
    fn close(&self) -> Result<(), TransportError>;
}

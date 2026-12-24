//! Cliente SSH (shell interativo com PTY), usando `russh`.
//!
//! Fluxo de [`SshTransport::connect`]:
//! 1. TCP com timeout;
//! 2. handshake; a chave do servidor passa pelo [`HostKeyVerifier`] (TOFU fica com quem
//!    chama: o core não conhece o banco). O timeout vale até o servidor apresentar a chave;
//!    o tempo que o usuário leva para confirmar uma chave nova não conta;
//! 3. login (senha → keyboard-interactive, ou chave privada) com timeout;
//! 4. canal de sessão + PTY `xterm-256color` + shell.
//!
//! Depois de conectado, duas tasks tokio:
//! - **leitora**: lê o canal e emite `Output`; no fim emite `Exited` (último evento), antecedido
//!   de `ConnectionLost` se a conexão caiu (sem fim do shell e sem `close`);
//! - **escritora**: executa `Write`/`Resize` da fila (limitada) e, no fim, fecha o canal e
//!   desconecta.
//!
//! `close` não passa pela fila: sinaliza as duas tasks direto. Cada comando em execução
//! (inclusive uma escrita esperando a janela do servidor) é abandonado no `close`, e o
//! fechamento educado (close + disconnect) tem prazo de [`CLOSE_TIMEOUT`]; depois disso a
//! conexão é largada. Keepalive a cada 30 s derruba a sessão se a rede cair (VPN).
//!
//! **Rekey:** o russh não chama `check_server_key` de novo na troca de chaves (só o servidor
//! já verificado pode iniciá-la). Risco aceito, registrado no threat model.
//!
//! Nada do que é digitado, lido ou usado no login vai para log. O `russh` recebe a senha
//! como `String` (cópia que não é zerada ao final; limitação da biblioteca).

mod algorithms;
mod auth;
pub mod tofu;

pub use auth::check_private_key;

use std::fmt;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use russh::client::{self, Handle};
use russh::keys::{HashAlg, PublicKeyOrCertificate};
use russh::{ChannelMsg, ChannelReadHalf, ChannelWriteHalf, Disconnect};
use thiserror::Error;
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot, watch};
use zeroize::Zeroizing;

use super::{Transport, TransportError, TransportEvent};

/// Maior bloco aceito por `write`. Colagens maiores devem ser fatiadas por quem chama.
pub const MAX_WRITE: usize = 64 * 1024;
/// Capacidade da fila de comandos. Cheia = `write`/`resize` devolvem `Busy`.
const COMMAND_CAPACITY: usize = 64;
/// Capacidade do canal de eventos. Cheio = a leitora espera (backpressure até o TCP).
const EVENT_CAPACITY: usize = 256;
/// Tempo máximo do login e da abertura do shell (TACACS/RADIUS podem ser lentos).
const AUTH_TIMEOUT: Duration = Duration::from_secs(30);
/// Intervalo do keepalive; 3 sem resposta derrubam a sessão.
const KEEPALIVE: Duration = Duration::from_secs(30);
/// Teto de defesa para a confirmação de uma chave nova (o verificador deve ter o seu).
const HOST_KEY_DECISION_MAX: Duration = Duration::from_secs(300);
/// Tempo máximo para fechar o canal e desconectar; depois disso a conexão é largada.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
/// Tipo de terminal anunciado ao servidor.
const TERM: &str = "xterm-256color";

/// Como autenticar. `Debug` não mostra o segredo.
pub enum SshAuth {
    /// Senha. Se o servidor não aceitar `password`, a mesma senha responde ao
    /// keyboard-interactive (comum com TACACS/RADIUS).
    Password(Zeroizing<String>),
    /// Chave privada em texto (OpenSSH, PEM ou PuTTY `.ppk`), com passphrase opcional.
    PrivateKey {
        key: Zeroizing<String>,
        passphrase: Option<Zeroizing<String>>,
    },
}

impl fmt::Debug for SshAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Password(_) => f.write_str("Password(***)"),
            Self::PrivateKey { .. } => f.write_str("PrivateKey(***)"),
        }
    }
}

/// Destino e opções da conexão.
#[derive(Debug, Clone)]
pub struct SshOptions {
    /// Endereço (IP ou hostname) já validado por quem chama.
    pub host: String,
    pub port: u16,
    pub username: String,
    /// Tamanho inicial do terminal.
    pub cols: u16,
    pub rows: u16,
    /// Timeout do TCP e do início do handshake.
    pub connect_timeout: Duration,
    /// Aceita algoritmos antigos (SHA-1, CBC, 3DES). Desligado por padrão.
    pub legacy_algorithms: bool,
}

impl SshOptions {
    /// Opções com porta 22, 80×24, timeout de 10 s e algoritmos modernos.
    pub fn new(host: impl Into<String>, username: impl Into<String>) -> Self {
        Self {
            host: host.into(),
            port: 22,
            username: username.into(),
            cols: 80,
            rows: 24,
            connect_timeout: Duration::from_secs(10),
            legacy_algorithms: false,
        }
    }
}

/// Chave pública apresentada pelo servidor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostKey {
    /// Tipo da chave, ex.: `ssh-ed25519`, `ssh-rsa`, `ecdsa-sha2-nistp256`.
    pub algorithm: String,
    /// Impressão digital no formato do OpenSSH: `SHA256:<base64>`.
    pub fingerprint: String,
}

/// Por que a chave do servidor foi recusada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKeyRejection {
    /// Difere da chave confiada antes: possível ataque (MITM) ou equipamento trocado.
    Changed,
    /// Chave nova que o usuário não confirmou (recusou ou não respondeu a tempo).
    NotTrusted,
}

/// Decide se a chave do servidor é confiável (TOFU fica com a implementação).
///
/// Para uma chave nova, a implementação pode perguntar ao usuário e esperar a resposta; ela
/// mesma deve limitar essa espera. A chave a gravar é a recebida aqui, nunca uma vinda da UI.
pub trait HostKeyVerifier: Send + Sync + 'static {
    fn verify(
        &self,
        host: &str,
        port: u16,
        key: &HostKey,
    ) -> impl Future<Output = Result<(), HostKeyRejection>> + Send;
}

/// Falhas ao conectar. As mensagens não incluem segredos nem saída do servidor.
#[derive(Debug, Error)]
pub enum SshConnectError {
    #[error("não foi possível alcançar o host")]
    Unreachable,
    #[error("conexão recusada pelo host")]
    Refused,
    #[error("tempo esgotado ao conectar")]
    Timeout,
    #[error("a chave do servidor mudou: conexão bloqueada")]
    HostKeyChanged,
    #[error("chave do servidor não confirmada")]
    HostKeyNotTrusted,
    /// Nenhum algoritmo em comum; `kind` = kex, key, cipher, mac ou compression.
    /// Equipamento antigo: tentar com "algoritmos legados".
    #[error("nenhum algoritmo {kind} em comum com o servidor")]
    NoCommonAlgorithm { kind: &'static str },
    #[error("usuário ou senha incorretos")]
    AuthFailed,
    #[error("chave privada inválida ou passphrase incorreta")]
    InvalidKey,
    #[error("o servidor recusou abrir o shell")]
    ChannelRefused,
    #[error("falha no protocolo SSH: {0}")]
    Protocol(String),
}

enum Command {
    Write(Vec<u8>),
    Resize(u16, u16),
}

/// Sessão SSH aberta. Descartar o handle encerra a sessão.
pub struct SshTransport {
    commands: mpsc::Sender<Command>,
    shutdown: Arc<watch::Sender<bool>>,
    /// `close`/`Drop` foram chamados: fim pedido aqui, não queda da conexão.
    closed_here: Arc<AtomicBool>,
}

impl fmt::Debug for SshTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SshTransport").finish_non_exhaustive()
    }
}

impl SshTransport {
    /// Conecta, autentica e abre o shell. Precisa rodar dentro de um runtime tokio.
    pub async fn connect<V: HostKeyVerifier>(
        options: SshOptions,
        auth: SshAuth,
        verifier: V,
    ) -> Result<(Self, mpsc::Receiver<TransportEvent>), SshConnectError> {
        let socket = tokio::time::timeout(
            options.connect_timeout,
            TcpStream::connect((options.host.as_str(), options.port)),
        )
        .await
        .map_err(|_| SshConnectError::Timeout)?
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::ConnectionRefused => SshConnectError::Refused,
            _ => SshConnectError::Unreachable,
        })?;
        let _ = socket.set_nodelay(true);

        let config = Arc::new(client::Config {
            preferred: algorithms::preferred(options.legacy_algorithms),
            gex: algorithms::gex(options.legacy_algorithms),
            keepalive_interval: Some(KEEPALIVE),
            keepalive_max: 3,
            nodelay: true,
            ..client::Config::default()
        });

        let (key_seen_tx, key_seen_rx) = oneshot::channel();
        let rejection = Arc::new(Mutex::new(None));
        // O russh roda o handshake numa task própria, que **não** morre quando este `connect`
        // desiste (timeout, erro, futuro descartado). Sem isto, uma chave que chegasse depois
        // ainda abriria a pergunta e poderia ser gravada. Saindo daqui por qualquer caminho,
        // o verificador é interrompido e chaves novas são recusadas (o rekey não verifica).
        let (aborted_tx, aborted_rx) = watch::channel(false);
        let _abort_on_exit = AbortOnDrop(aborted_tx);
        let handler = Client {
            verifier,
            host: options.host.clone(),
            port: options.port,
            key_seen: Some(key_seen_tx),
            rejection: Arc::clone(&rejection),
            aborted: aborted_rx,
        };

        // Timeout só até o servidor mostrar a chave; depois a confirmação é do usuário.
        let handshake = client::connect_stream(config, socket, handler);
        let deadline = async {
            if tokio::time::timeout(options.connect_timeout, key_seen_rx)
                .await
                .is_err()
            {
                return SshConnectError::Timeout;
            }
            tokio::time::sleep(HOST_KEY_DECISION_MAX).await;
            SshConnectError::HostKeyNotTrusted
        };
        let mut handle = tokio::select! {
            result = handshake => result.map_err(|e| {
                let rejected = *rejection.lock().unwrap_or_else(PoisonError::into_inner);
                match rejected {
                    Some(HostKeyRejection::Changed) => SshConnectError::HostKeyChanged,
                    Some(HostKeyRejection::NotTrusted) => SshConnectError::HostKeyNotTrusted,
                    None => map_error(e),
                }
            })?,
            err = deadline => return Err(err),
        };

        let (read, write) = tokio::time::timeout(AUTH_TIMEOUT, async {
            auth::authenticate(
                &mut handle,
                &options.username,
                &auth,
                options.legacy_algorithms,
            )
            .await?;
            drop(auth);
            open_shell(&handle, options.cols, options.rows).await
        })
        .await
        .map_err(|_| SshConnectError::Timeout)??;

        let (cmd_tx, cmd_rx) = mpsc::channel(COMMAND_CAPACITY);
        let (event_tx, event_rx) = mpsc::channel(EVENT_CAPACITY);
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let shutdown_tx = Arc::new(shutdown_tx);
        let closed_here = Arc::new(AtomicBool::new(false));

        tokio::spawn(reader(
            read,
            event_tx,
            shutdown_rx.clone(),
            Arc::clone(&shutdown_tx),
            Arc::clone(&closed_here),
        ));
        tokio::spawn(writer(
            write,
            handle,
            cmd_rx,
            shutdown_rx,
            Arc::clone(&shutdown_tx),
        ));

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

impl Transport for SshTransport {
    fn write(&self, data: &[u8]) -> Result<(), TransportError> {
        if data.len() > MAX_WRITE {
            return Err(TransportError::TooLarge { max: MAX_WRITE });
        }
        if data.is_empty() {
            return Ok(());
        }
        self.enqueue(Command::Write(data.to_vec()))
    }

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

impl Drop for SshTransport {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

/// Marca o `connect` como encerrado quando sai de escopo (inclusive por descarte do futuro).
struct AbortOnDrop(watch::Sender<bool>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.send_replace(true);
    }
}

/// Handler do russh: só verifica a host key. O resto usa os padrões da biblioteca.
struct Client<V> {
    verifier: V,
    host: String,
    port: u16,
    key_seen: Option<oneshot::Sender<()>>,
    rejection: Arc<Mutex<Option<HostKeyRejection>>>,
    /// `true` (ou remetente descartado) = o `connect` já terminou.
    aborted: watch::Receiver<bool>,
}

impl<V> Client<V> {
    fn reject(&self, why: HostKeyRejection) -> Result<bool, russh::Error> {
        *self
            .rejection
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(why);
        Ok(false)
    }
}

impl<V: HostKeyVerifier> client::Handler for Client<V> {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        if let Some(tx) = self.key_seen.take() {
            let _ = tx.send(());
        }
        // Não anunciamos algoritmos de certificado; se vier um, recusa.
        let PublicKeyOrCertificate::PublicKey { key, .. } = server_key else {
            return self.reject(HostKeyRejection::NotTrusted);
        };
        let host_key = HostKey {
            algorithm: key.algorithm().as_str().to_owned(),
            fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
        };
        let mut aborted = self.aborted.clone();
        if *aborted.borrow() {
            return self.reject(HostKeyRejection::NotTrusted);
        }
        // Descartar o `verify` no meio fecha a pergunta (o verificador cuida disso no Drop).
        let decision = tokio::select! {
            decision = self.verifier.verify(&self.host, self.port, &host_key) => Some(decision),
            _ = aborted.wait_for(|done| *done) => None,
        };
        match decision {
            Some(Ok(())) => Ok(true),
            Some(Err(why)) => self.reject(why),
            None => self.reject(HostKeyRejection::NotTrusted),
        }
    }
}

async fn open_shell(
    handle: &Handle<Client<impl HostKeyVerifier>>,
    cols: u16,
    rows: u16,
) -> Result<(ChannelReadHalf, ChannelWriteHalf<client::Msg>), SshConnectError> {
    let channel = handle
        .channel_open_session()
        .await
        .map_err(|_| SshConnectError::ChannelRefused)?;
    channel
        .request_pty(
            false,
            TERM,
            cols.max(1).into(),
            rows.max(1).into(),
            0,
            0,
            &[],
        )
        .await
        .map_err(map_error)?;
    channel.request_shell(false).await.map_err(map_error)?;
    Ok(channel.split())
}

/// Converte o erro do russh sem repassar detalhes internos (listas de algoritmos etc.).
fn map_error(e: russh::Error) -> SshConnectError {
    use russh::AlgorithmKind as K;
    match e {
        russh::Error::NoCommonAlgo { kind, .. } => SshConnectError::NoCommonAlgorithm {
            kind: match kind {
                K::Kex => "kex",
                K::Key => "host key",
                K::Cipher => "cipher",
                K::Mac => "mac",
                K::Compression => "compression",
            },
        },
        russh::Error::IO(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
            SshConnectError::Refused
        }
        russh::Error::IO(_) | russh::Error::HUP | russh::Error::Disconnect => {
            SshConnectError::Protocol("conexão encerrada pelo servidor".into())
        }
        russh::Error::ConnectionTimeout | russh::Error::KeepaliveTimeout => {
            SshConnectError::Timeout
        }
        russh::Error::Version => {
            SshConnectError::Protocol("o host não respondeu como servidor SSH".into())
        }
        // Sem repassar o texto da biblioteca (detalhes internos, mensagens de panic).
        _ => SshConnectError::Protocol("erro na negociação SSH".into()),
    }
}

/// Lê o canal até o fim e entrega os eventos. Emite `Exited` por último.
///
/// Queda (`ConnectionLost`): o canal acabou sem o servidor fechá-lo nem informar o código de
/// saída (rede/keepalive), ou a escritora parou por erro de envio, sem `close` daqui.
async fn reader(
    mut read: ChannelReadHalf,
    events: mpsc::Sender<TransportEvent>,
    mut shutdown: watch::Receiver<bool>,
    stop_all: Arc<watch::Sender<bool>>,
    closed_here: Arc<AtomicBool>,
) {
    let mut code = None;
    let mut ended_by_server = false;
    let mut consumer_gone = false;
    loop {
        let msg = tokio::select! {
            _ = shutdown.wait_for(|closed| *closed) => break,
            msg = read.wait() => msg,
        };
        let bytes = match msg {
            Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => data,
            Some(ChannelMsg::ExitStatus { exit_status }) => {
                code = Some(exit_status);
                ended_by_server = true;
                continue;
            }
            Some(ChannelMsg::Close) => {
                ended_by_server = true;
                break;
            }
            None => break,
            Some(_) => continue,
        };
        // Quem consome pode ter parado de ler: o `close` não pode depender disso.
        let sent = tokio::select! {
            _ = shutdown.wait_for(|closed| *closed) => false,
            r = events.send(TransportEvent::Output(bytes.to_vec())) => r.is_ok(),
        };
        if !sent {
            consumer_gone = !*shutdown.borrow();
            break;
        }
    }
    stop_all.send_replace(true);
    drop(read);
    let lost = !ended_by_server && !consumer_gone && !closed_here.load(Ordering::SeqCst);
    let _ = tokio::time::timeout(CLOSE_TIMEOUT, async {
        if lost {
            events.send(TransportEvent::ConnectionLost).await?;
        }
        events.send(TransportEvent::Exited(code)).await
    })
    .await;
}

/// Executa os comandos da fila; no fim fecha o canal e desconecta (com prazo).
async fn writer<V: HostKeyVerifier>(
    write: ChannelWriteHalf<client::Msg>,
    handle: Handle<Client<V>>,
    mut commands: mpsc::Receiver<Command>,
    mut shutdown: watch::Receiver<bool>,
    stop_all: Arc<watch::Sender<bool>>,
) {
    loop {
        let cmd = tokio::select! {
            _ = shutdown.wait_for(|closed| *closed) => break,
            cmd = commands.recv() => cmd,
        };
        let Some(cmd) = cmd else { break };
        // Escrita pode esperar a janela do servidor para sempre: `close` interrompe.
        let ok = tokio::select! {
            _ = shutdown.wait_for(|closed| *closed) => false,
            ok = run(&write, cmd) => ok,
        };
        if !ok {
            break;
        }
    }
    stop_all.send_replace(true);
    let _ = tokio::time::timeout(CLOSE_TIMEOUT, async {
        let _ = write.close().await;
        let _ = handle.disconnect(Disconnect::ByApplication, "", "en").await;
    })
    .await;
    // Soltar o handle e o canal encerra a sessão do russh e o TCP.
    drop(write);
    drop(handle);
}

async fn run(write: &ChannelWriteHalf<client::Msg>, cmd: Command) -> bool {
    match cmd {
        Command::Write(bytes) => write.data_bytes(bytes).await.is_ok(),
        Command::Resize(cols, rows) => write
            .window_change(cols.into(), rows.into(), 0, 0)
            .await
            .is_ok(),
    }
}

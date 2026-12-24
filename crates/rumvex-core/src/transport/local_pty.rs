//! Shell local via pseudo-terminal (ConPTY no Windows), usando `portable-pty`.
//!
//! O `portable-pty` é bloqueante, então cada sessão usa 3 threads:
//! - **leitora**: lê o PTY e emite `Output`; no fim da leitura emite `Exited` (último evento);
//! - **controle**: executa `Write`/`Resize` vindos da fila de comandos (limitada);
//! - **espera**: aguarda o processo terminar, fecha o PTY e avisa as outras duas.
//!
//! `close` mata o processo direto, sem passar pela fila: uma escrita travada não impede o
//! encerramento. Quando o processo sai, a thread de espera fecha o PTY, o que destrava a
//! escrita (pipe quebrado) e faz a leitora receber fim de leitura.
//!
//! Nada do que é digitado ou lido vai para log.
//!
//! **ConPTY:** ao abrir, ele envia `ESC[6n` (pergunta a posição do cursor) e só inicia o
//! shell depois que o terminal responde (`ESC[linha;colunaR`). Quem responde é o terminal
//! (xterm.js faz isso sozinho); este transport só repassa bytes, sem interpretar.

use std::io::{ErrorKind, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use tokio::sync::mpsc;

use super::{Transport, TransportError, TransportEvent};

/// Maior bloco aceito por `write`. Colagens maiores devem ser fatiadas por quem chama.
pub const MAX_WRITE: usize = 64 * 1024;
/// Capacidade da fila de comandos. Cheia = `write`/`resize` devolvem `Busy`.
const COMMAND_CAPACITY: usize = 64;
/// Capacidade do canal de eventos. Cheio = a leitora espera (backpressure).
const EVENT_CAPACITY: usize = 256;
/// Tamanho do buffer de leitura do PTY.
const READ_BUF: usize = 16 * 1024;
/// Quanto a leitora espera pelo código de saída depois do fim da leitura.
const EXIT_CODE_WAIT: Duration = Duration::from_secs(2);

type Killer = Box<dyn ChildKiller + Send + Sync>;
type SharedMaster = Arc<Mutex<Option<Box<dyn MasterPty + Send>>>>;

/// Pasta do Windows a partir do `SystemRoot`. Só vale se for absoluto e local: um valor como
/// "." tornaria o caminho relativo à pasta atual do app, e `\\servidor\share` (UNC, também
/// "absoluto") executaria um programa da rede. Fora disso, `C:\Windows`.
#[cfg(windows)]
fn system_root(value: Option<std::ffi::OsString>) -> std::path::PathBuf {
    use std::path::PathBuf;
    value
        .map(PathBuf::from)
        .filter(|root| root.is_absolute() && !root.to_string_lossy().starts_with(r"\\"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
}

/// Shell do usuário no Linux/macOS: o `SHELL` da sessão, se for um caminho absoluto que existe.
/// Fora disso, bash; sem bash, `sh`.
#[cfg(not(windows))]
fn user_shell(value: Option<std::ffi::OsString>) -> std::path::PathBuf {
    use std::path::PathBuf;
    value
        .map(PathBuf::from)
        .into_iter()
        .chain([PathBuf::from("/bin/bash")])
        .find(|shell| shell.is_absolute() && shell.is_file())
        .unwrap_or_else(|| PathBuf::from("/bin/sh"))
}

/// Shells locais permitidos. Lista fechada: a UI escolhe um destes, nunca um caminho.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalShell {
    /// Windows PowerShell 5.1 (padrão).
    PowerShell,
    /// Prompt de comando (`cmd.exe`).
    Cmd,
    /// Linux pelo WSL (`wsl.exe`), na distribuição padrão e na pasta pessoal do Linux. Precisa
    /// do WSL instalado; sem ele, o próprio `wsl.exe` explica como instalar.
    Wsl,
    /// Shell do usuário no Linux/macOS (bash, zsh...). Os outros três são só do Windows.
    System,
}

impl LocalShell {
    /// Monta o comando com caminho absoluto (não depende do `PATH`).
    #[cfg(windows)]
    fn command(self) -> Result<CommandBuilder, TransportError> {
        let system32 = system_root(std::env::var_os("SystemRoot")).join("System32");

        let mut cmd = match self {
            Self::PowerShell => {
                let mut cmd =
                    CommandBuilder::new(system32.join(r"WindowsPowerShell\v1.0\powershell.exe"));
                cmd.arg("-NoLogo");
                cmd
            }
            Self::Cmd => CommandBuilder::new(system32.join("cmd.exe")),
            Self::Wsl => {
                let mut cmd = CommandBuilder::new(system32.join("wsl.exe"));
                // `~`: começa na pasta pessoal do Linux, não em /mnt/c/Users/...
                cmd.arg("~");
                cmd
            }
            Self::System => return Err(TransportError::Unsupported),
        };
        if let Some(home) = std::env::var_os("USERPROFILE") {
            cmd.cwd(home);
        }
        cmd.env("TERM", "xterm-256color");
        Ok(cmd)
    }

    #[cfg(not(windows))]
    fn command(self) -> Result<CommandBuilder, TransportError> {
        if self != Self::System {
            return Err(TransportError::Unsupported);
        }
        let mut cmd = CommandBuilder::new(user_shell(std::env::var_os("SHELL")));
        if let Some(home) = std::env::var_os("HOME") {
            cmd.cwd(home);
        }
        cmd.env("TERM", "xterm-256color");
        Ok(cmd)
    }
}

enum Command {
    Write(Vec<u8>),
    Resize(PtySize),
    /// Só acorda a thread de controle para ela conferir que a sessão acabou.
    Wake,
}

/// Sessão de shell local. Descartar o handle encerra a sessão.
pub struct LocalPtyTransport {
    commands: std_mpsc::SyncSender<Command>,
    killer: Mutex<Killer>,
}

impl std::fmt::Debug for LocalPtyTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalPtyTransport").finish_non_exhaustive()
    }
}

impl LocalPtyTransport {
    /// Abre o shell num PTY de `cols` × `rows` e devolve o handle e o canal de eventos.
    pub fn spawn(
        shell: LocalShell,
        cols: u16,
        rows: u16,
    ) -> Result<(Self, mpsc::Receiver<TransportEvent>), TransportError> {
        let cmd = shell.command()?;

        let pair = native_pty_system()
            .openpty(pty_size(cols, rows))
            .map_err(spawn_err)?;
        let mut reader = pair.master.try_clone_reader().map_err(spawn_err)?;
        let mut writer = pair.master.take_writer().map_err(spawn_err)?;

        let mut child = pair.slave.spawn_command(cmd).map_err(spawn_err)?;
        // Sem isso a leitora nunca recebe fim de leitura quando o processo sai.
        drop(pair.slave);
        let master: SharedMaster = Arc::new(Mutex::new(Some(pair.master)));

        let killer = child.clone_killer();
        let mut reader_killer = child.clone_killer();
        let mut cleanup_killer = child.clone_killer();
        let mut abort = move |e: std::io::Error| {
            let _ = cleanup_killer.kill();
            TransportError::Spawn(e.to_string())
        };

        let finished = Arc::new(AtomicBool::new(false));
        let (cmd_tx, cmd_rx) = std_mpsc::sync_channel::<Command>(COMMAND_CAPACITY);
        let (event_tx, event_rx) = mpsc::channel(EVENT_CAPACITY);
        let (exit_tx, exit_rx) = std_mpsc::channel::<Option<u32>>();

        // Espera: aguarda o processo, entrega o código, fecha o PTY e acorda o controle.
        let waiter_master = Arc::clone(&master);
        let waiter_finished = Arc::clone(&finished);
        let waiter_cmd = cmd_tx.clone();
        thread::Builder::new()
            .name("pty-wait".into())
            .spawn(move || {
                let code = child.wait().ok().map(|status| status.exit_code());
                let _ = exit_tx.send(code);
                // Fechar o ConPTY: a leitora recebe EOF e uma escrita travada falha.
                drop(lock(&waiter_master).take());
                waiter_finished.store(true, Ordering::SeqCst);
                // Fila cheia também acorda o controle; aqui não pode bloquear.
                let _ = waiter_cmd.try_send(Command::Wake);
            })
            .map_err(&mut abort)?;

        // Controle: escreve e redimensiona até a sessão acabar.
        let control_master = Arc::clone(&master);
        let control_finished = Arc::clone(&finished);
        thread::Builder::new()
            .name("pty-ctl".into())
            .spawn(move || {
                for command in cmd_rx {
                    if control_finished.load(Ordering::SeqCst) {
                        break;
                    }
                    match command {
                        Command::Write(data) => {
                            if writer
                                .write_all(&data)
                                .and_then(|()| writer.flush())
                                .is_err()
                            {
                                break;
                            }
                        }
                        Command::Resize(size) => {
                            if let Some(master) = lock(&control_master).as_ref() {
                                let _ = master.resize(size);
                            }
                        }
                        Command::Wake => {}
                    }
                }
                // Fila descartada: `write`/`resize` passam a devolver `Closed`.
            })
            .map_err(&mut abort)?;

        // Leitora: repassa a saída; se ninguém mais consome os eventos, encerra a sessão.
        thread::Builder::new()
            .name("pty-read".into())
            .spawn(move || {
                let mut buf = vec![0u8; READ_BUF];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            let chunk = TransportEvent::Output(buf[..n].to_vec());
                            if event_tx.blocking_send(chunk).is_err() {
                                let _ = reader_killer.kill();
                                return;
                            }
                        }
                        Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
                let code = exit_rx.recv_timeout(EXIT_CODE_WAIT).ok().flatten();
                let _ = event_tx.blocking_send(TransportEvent::Exited(code));
            })
            .map_err(&mut abort)?;

        Ok((
            Self {
                commands: cmd_tx,
                killer: Mutex::new(killer),
            },
            event_rx,
        ))
    }

    fn enqueue(&self, command: Command) -> Result<(), TransportError> {
        self.commands.try_send(command).map_err(|e| match e {
            std_mpsc::TrySendError::Full(_) => TransportError::Busy,
            std_mpsc::TrySendError::Disconnected(_) => TransportError::Closed,
        })
    }
}

impl Transport for LocalPtyTransport {
    fn write(&self, data: &[u8]) -> Result<(), TransportError> {
        if data.len() > MAX_WRITE {
            return Err(TransportError::TooLarge { max: MAX_WRITE });
        }
        self.enqueue(Command::Write(data.to_vec()))
    }

    fn resize(&self, cols: u16, rows: u16) -> Result<(), TransportError> {
        self.enqueue(Command::Resize(pty_size(cols, rows)))
    }

    fn close(&self) -> Result<(), TransportError> {
        // Fora da fila. Processo já encerrado = erro ignorado: idempotente.
        let _ = lock(&self.killer).kill();
        Ok(())
    }
}

impl Drop for LocalPtyTransport {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

/// Trava o mutex mesmo se outra thread entrou em pânico com ele (o dado continua válido).
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn pty_size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        rows: rows.max(1),
        cols: cols.max(1),
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn spawn_err(e: impl std::fmt::Display) -> TransportError {
    TransportError::Spawn(e.to_string())
}

#[cfg(all(test, unix))]
mod unix_tests {
    use super::user_shell;
    use std::path::PathBuf;

    #[test]
    fn user_shell_so_aceita_caminho_absoluto_que_existe() {
        assert_eq!(user_shell(Some("/bin/sh".into())), PathBuf::from("/bin/sh"));
        let padrao = user_shell(None);
        assert!(padrao.is_file());
        for ruim in ["", "bash", "./bash", "/nao/existe", "/tmp"] {
            assert_eq!(user_shell(Some(ruim.into())), padrao, "{ruim}");
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::system_root;
    use std::path::PathBuf;

    #[test]
    fn system_root_so_aceita_caminho_absoluto_e_local() {
        let ok = system_root(Some(r"D:\Windows".into()));
        assert_eq!(ok, PathBuf::from(r"D:\Windows"));
        for ruim in [
            ".",
            r"Windows",
            r"\\servidor\share",
            r"\\?\UNC\servidor\share",
        ] {
            assert_eq!(
                system_root(Some(ruim.into())),
                PathBuf::from(r"C:\Windows"),
                "{ruim}"
            );
        }
        assert_eq!(system_root(None), PathBuf::from(r"C:\Windows"));
    }
}

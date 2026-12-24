//! Histórico de sessão (ADR-0006): liga o terminal (`rumvex-core`) ao arquivo criptografado
//! (`rumvex-store`) e atende a tela. A tela só manda ids; nunca um caminho.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rumvex_core::history::{HistoryStatus, HistoryTap, HistoryWriter, WriteFailed};
use rumvex_store::{
    History, HistoryLimits, HistoryPage, HistoryRecording, HistorySession, HistoryState, Id, Store,
    StoreError,
};
use serde::Serialize;
use tauri::State;

use super::error::{CommandError, ErrorKind};
use crate::state::blocking;

/// Pasta dos textos, ao lado do banco.
const HISTORY_DIR: &str = "historico";
/// Ao sair do app, quanto esperar as sessões abertas terminarem de gravar.
const EXIT_WAIT: Duration = Duration::from_secs(2);

/// Histórico e as sessões abertas que podem ser guardadas. Indisponível (sem banco) não impede
/// conectar.
#[derive(Default)]
pub struct HistoryHub {
    history: Option<Arc<History>>,
    /// Ficam aqui até terminar de gravar, mesmo com a sessão já fechada.
    taps: Mutex<Vec<(Id, Arc<HistoryTap>)>>,
}

impl HistoryHub {
    pub fn open(store: Option<Arc<Store>>, dir: Option<PathBuf>) -> Self {
        let history = store.zip(dir).and_then(|(store, dir)| {
            History::open(store, dir.join(HISTORY_DIR), HistoryLimits::default()).ok()
        });
        Self {
            history: history.map(Arc::new),
            taps: Mutex::default(),
        }
    }

    pub(crate) fn get(&self) -> Result<Arc<History>, CommandError> {
        self.history.clone().ok_or_else(|| {
            CommandError::new(
                ErrorKind::StoreUnavailable,
                "histórico indisponível (o terminal continua funcionando)",
            )
        })
    }

    fn taps(&self) -> MutexGuard<'_, Vec<(Id, Arc<HistoryTap>)>> {
        self.taps.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Prepara o histórico de uma sessão do host. Já começa a guardar se estiver ligado nele.
    /// `armed`: ver [`HistoryTap::new`].
    pub fn attach(
        &self,
        host_id: Id,
        armed: bool,
        notify: impl Fn(HistoryStatus) + Send + Sync + 'static,
    ) -> Option<Arc<HistoryTap>> {
        let history = self.history.clone()?;
        let index = Arc::clone(&history);
        let open = move || {
            let recording = history.start(host_id).map_err(|_| WriteFailed)?;
            Ok(Box::new(Writer(recording)) as Box<dyn HistoryWriter>)
        };
        let tap = Arc::new(HistoryTap::new(armed, open, notify));
        let mut taps = self.taps();
        taps.retain(|(_, tap)| !tap.is_finished());
        taps.push((host_id, Arc::clone(&tap)));
        // Com a lista presa: desligar neste instante também alcança esta sessão.
        tap.set_enabled(index.is_enabled(host_id).unwrap_or(false));
        drop(taps);
        Some(tap)
    }

    /// Liga ou desliga nas sessões já abertas do host.
    pub fn apply(&self, host_id: Id, enabled: bool) {
        let taps = self.taps();
        for (_, tap) in taps.iter().filter(|(id, _)| *id == host_id) {
            tap.set_enabled(enabled);
        }
    }

    /// O host foi apagado: as sessões abertas dele nunca mais guardam nada, nem se outro host
    /// receber o mesmo id.
    pub fn forget(&self, host_id: Id) {
        self.taps().retain(|(id, tap)| {
            if *id == host_id {
                tap.end();
            }
            *id != host_id
        });
    }

    /// Apaga do disco o que ficou sem índice (host apagado).
    pub fn sweep(&self) {
        if let Some(history) = &self.history {
            let _ = history.clean();
        }
    }

    /// O app está saindo: termina de gravar as sessões abertas, com prazo.
    pub fn finish_all(&self) {
        let taps: Vec<_> = self.taps().iter().map(|(_, t)| Arc::clone(t)).collect();
        for tap in &taps {
            tap.end();
        }
        let deadline = Instant::now() + EXIT_WAIT;
        for tap in &taps {
            tap.wait_finished(deadline.saturating_duration_since(Instant::now()));
        }
    }
}

struct Writer(HistoryRecording);

impl HistoryWriter for Writer {
    fn line(&mut self, at: i64, text: &str) -> Result<(), WriteFailed> {
        self.0.line(at, text).map_err(|_| WriteFailed)
    }
    fn flush(&mut self) -> Result<(), WriteFailed> {
        self.0.flush().map_err(|_| WriteFailed)
    }
    fn finish(self: Box<Self>) -> Result<(), WriteFailed> {
        self.0.finish().map_err(|_| WriteFailed)
    }
}

/// Situação para o sinal da aba.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HistoryStatusInfo {
    Off,
    Waiting,
    Recording,
    Failed,
}

impl From<HistoryStatus> for HistoryStatusInfo {
    fn from(status: HistoryStatus) -> Self {
        match status {
            HistoryStatus::Off => Self::Off,
            HistoryStatus::Waiting => Self::Waiting,
            HistoryStatus::Recording => Self::Recording,
            HistoryStatus::Failed => Self::Failed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistorySessionInfo {
    pub id: Id,
    pub started_at: i64,
    pub ended_at: i64,
    pub bytes: i64,
    /// `open`, `ended` ou `interrupted`.
    pub state: &'static str,
}

impl From<HistorySession> for HistorySessionInfo {
    fn from(s: HistorySession) -> Self {
        Self {
            id: s.id,
            started_at: s.started_at,
            ended_at: s.ended_at,
            bytes: s.bytes,
            state: match s.state {
                HistoryState::Open => "open",
                HistoryState::Ended => "ended",
                HistoryState::Interrupted => "interrupted",
            },
        }
    }
}

/// Histórico de um host, como o painel mostra.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostHistory {
    pub enabled: bool,
    pub sessions: Vec<HistorySessionInfo>,
}

/// Uma parte do texto. Ver [`HistoryPage`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPageInfo {
    pub text: String,
    pub next: Option<u32>,
    pub gap: bool,
    pub damaged: bool,
}

impl From<HistoryPage> for HistoryPageInfo {
    fn from(page: HistoryPage) -> Self {
        Self {
            text: page.text,
            next: page.next,
            gap: page.gap,
            damaged: page.damaged,
        }
    }
}

async fn with_history<T: Send + 'static>(
    hub: State<'_, HistoryHub>,
    work: impl FnOnce(&History) -> Result<T, StoreError> + Send + 'static,
) -> Result<T, CommandError> {
    let history = hub.get()?;
    blocking(move || Ok(work(&history)?)).await
}

/// Situação e sessões guardadas de um host.
#[tauri::command]
pub async fn history_list(
    host_id: Id,
    hub: State<'_, HistoryHub>,
) -> Result<HostHistory, CommandError> {
    with_history(hub, move |h| {
        Ok(HostHistory {
            enabled: h.is_enabled(host_id)?,
            sessions: h.sessions(host_id)?.into_iter().map(Into::into).collect(),
        })
    })
    .await
}

/// Liga ou desliga o histórico de um host. Vale na hora para as sessões já abertas.
#[tauri::command]
pub async fn history_set_enabled(
    host_id: Id,
    enabled: bool,
    hub: State<'_, HistoryHub>,
) -> Result<(), CommandError> {
    if !enabled {
        // Para de guardar mesmo que o banco falhe a seguir.
        hub.apply(host_id, false);
    }
    with_history(hub.clone(), move |h| h.set_enabled(host_id, enabled)).await?;
    hub.apply(host_id, enabled);
    Ok(())
}

/// Lê uma parte do texto de uma sessão (`part` ausente = a primeira).
#[tauri::command]
pub async fn history_read(
    id: Id,
    part: Option<u32>,
    hub: State<'_, HistoryHub>,
) -> Result<HistoryPageInfo, CommandError> {
    with_history(hub, move |h| Ok(h.read(id, part)?.into())).await
}

/// Apaga uma sessão guardada.
#[tauri::command]
pub async fn history_delete(id: Id, hub: State<'_, HistoryHub>) -> Result<(), CommandError> {
    with_history(hub, move |h| h.delete(id)).await
}

/// Apaga todas as sessões guardadas de um host (menos as que estão sendo guardadas).
#[tauri::command]
pub async fn history_delete_all(
    host_id: Id,
    hub: State<'_, HistoryHub>,
) -> Result<(), CommandError> {
    with_history(hub, move |h| h.delete_all(host_id)).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use rumvex_core::history::HistorySink;
    use rumvex_core::session::{OutputSink, SessionEnd};
    use rumvex_store::{MemorySecretStore, Protocol};

    struct Nada;
    impl OutputSink for Nada {
        fn output(&self, _: Vec<u8>) {}
        fn exited(&self, _: SessionEnd) {}
    }

    #[test]
    fn da_saida_do_terminal_ate_o_texto_lido() {
        let dir = std::env::temp_dir().join(format!("rumvex-hub-{}", std::process::id()));
        let store = Arc::new(Store::open_in_memory(Box::new(MemorySecretStore::new())).unwrap());
        let host = store
            .ensure_host("192.0.2.1", 23, Protocol::Telnet)
            .unwrap()
            .id;
        let hub = HistoryHub::open(Some(store), Some(dir.clone()));
        let history = hub.get().unwrap();

        let tap = hub.attach(host, true, |_| {}).unwrap();
        let sink = HistorySink::new(Arc::new(Nada), Arc::clone(&tap));
        sink.output(b"nao guarda\r\n".to_vec());
        // Ligar com a sessão aberta vale na hora.
        history.set_enabled(host, true).unwrap();
        hub.apply(host, true);
        sink.output(b"\x1b[32mSW-LAB-01#\x1b[0m show ver\r\n".to_vec());
        // Sair do app termina a gravação.
        hub.finish_all();

        let sessoes = history.sessions(host).unwrap();
        assert_eq!(sessoes.len(), 1);
        assert_eq!(sessoes[0].state, HistoryState::Ended);
        let page = history.read(sessoes[0].id, None).unwrap();
        assert!(
            page.text.ends_with("\tSW-LAB-01# show ver\n"),
            "{}",
            page.text
        );
        assert_eq!(page.text.lines().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Telnet de verdade: senha digitada no campo de usuário (o equipamento repete na tela), depois
    /// o login certo, um comando corrigido com backspace e o fim.
    #[test]
    #[ignore = "precisa de test-infra/up.ps1"]
    fn telnet_real_guarda_so_depois_do_login() {
        use super::super::remote::{open_session, session_sink};
        use super::super::session::ChannelSink;
        use crate::state::PageGenerations;
        use rumvex_core::session::SessionManager;
        use rumvex_core::transport::telnet::{TelnetOptions, TelnetTransport};
        use tauri::ipc::{Channel, InvokeResponseBody};

        const ERRADA: &str = "Senha-No-Lugar-Errado-9";
        let dir = std::env::temp_dir().join(format!("rumvex-telnet-{}", std::process::id()));
        let store = Arc::new(Store::open_in_memory(Box::new(MemorySecretStore::new())).unwrap());
        let host = store
            .ensure_host("127.0.0.1", 2323, Protocol::Telnet)
            .unwrap()
            .id;
        let hub = HistoryHub::open(Some(Arc::clone(&store)), Some(dir.clone()));
        let history = hub.get().unwrap();
        history.set_enabled(host, true).unwrap();
        let tela: Arc<Mutex<String>> = Arc::default();

        tauri::async_runtime::block_on(async {
            let mut options = TelnetOptions::new("127.0.0.1".to_owned());
            options.port = 2323;
            options.cols = 120;
            options.rows = 30;
            let (transport, events) = TelnetTransport::connect(options).await.unwrap();
            let copia = Arc::clone(&tela);
            let base = ChannelSink {
                output: Channel::new(move |body| {
                    if let InvokeResponseBody::Raw(bytes) = body {
                        copia
                            .lock()
                            .unwrap()
                            .push_str(&String::from_utf8_lossy(&bytes));
                    }
                    Ok(())
                }),
                exit: Channel::new(|_| Ok(())),
            };
            let typed = Arc::default();
            let sink = session_sink(base, Some((store, host)), &typed, &hub, false, |_| {});
            let manager = SessionManager::new();
            let id = open_session(
                &manager,
                &PageGenerations::default(),
                ("main", 0),
                Box::new(transport),
                events,
                sink,
                typed,
            )
            .unwrap();
            let espera = async |texto: &str, vezes: usize| {
                for _ in 0..150 {
                    if tela.lock().unwrap().matches(texto).count() >= vezes {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                panic!("não apareceu {texto:?}: {}", tela.lock().unwrap());
            };
            let digita = |texto: &str| manager.write("main", id, texto.as_bytes()).unwrap();
            espera("login:", 1).await;
            digita(&format!("{ERRADA}\r"));
            espera("assword:", 1).await;
            digita("x\r");
            espera("login:", 2).await;
            digita("rumvex\r");
            espera("assword:", 2).await;
            digita("rumvex-teste\r");
            espera("$", 1).await;
            digita("echo resultaod\x7f\x7fdo-ok\r");
            espera("\nresultado-ok", 1).await;
            manager.close("main", id).unwrap();
            tokio::time::sleep(Duration::from_millis(300)).await;
        });
        hub.finish_all();

        assert!(
            tela.lock().unwrap().contains(ERRADA),
            "o cenário precisa do eco"
        );
        let sessoes = history.sessions(host).unwrap();
        assert_eq!(sessoes.len(), 1);
        let text = history.read(sessoes[0].id, None).unwrap().text;
        println!("{text}");
        assert!(!text.contains(ERRADA) && !text.contains("rumvex-teste"));
        assert!(text.contains("echo resultado-ok\n") && text.contains("\tresultado-ok\n"));
        assert!(!text.contains('\u{1b}'));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sem_banco_o_terminal_segue_e_a_tela_recebe_erro() {
        let hub = HistoryHub::open(None, None);
        assert!(hub.attach(1, true, |_| {}).is_none());
        assert_eq!(hub.get().unwrap_err().kind, ErrorKind::StoreUnavailable);
        hub.apply(1, true);
        hub.forget(1);
        hub.sweep();
        hub.finish_all();
    }

    #[test]
    fn formato_para_a_tela() {
        let info = HistorySessionInfo::from(HistorySession {
            id: 1,
            started_at: 2,
            ended_at: 3,
            bytes: 4,
            state: HistoryState::Interrupted,
        });
        assert_eq!(
            serde_json::to_string(&info).unwrap(),
            r#"{"id":1,"startedAt":2,"endedAt":3,"bytes":4,"state":"interrupted"}"#
        );
        assert_eq!(
            serde_json::to_string(&HistoryStatusInfo::from(HistoryStatus::Waiting)).unwrap(),
            r#""waiting""#
        );
    }
}

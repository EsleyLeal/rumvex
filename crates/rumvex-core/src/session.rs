//! Sessões abertas e agrupamento da saída em lotes (ADR-0002).
//!
//! Cada sessão tem um transport (entrada) e uma task tokio que junta a saída em lotes:
//! envia quando passam [`BATCH_INTERVAL`] desde o primeiro byte pendente **ou** quando
//! acumula [`BATCH_MAX_BYTES`], o que vier antes. Isso evita milhares de mensagens IPC
//! por segundo com saída intensa (risco R1). O destino é um [`OutputSink`] por sessão:
//! o core não conhece Tauri, abas nem UI.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use thiserror::Error;
use tokio::sync::mpsc::Receiver;
use tokio::time::{Instant, timeout_at};

use crate::transport::{Transport, TransportError, TransportEvent};

/// Tempo máximo que um byte espera antes de ser enviado.
pub const BATCH_INTERVAL: Duration = Duration::from_millis(12);
/// Tamanho que dispara o envio na hora, sem esperar o tempo.
pub const BATCH_MAX_BYTES: usize = 64 * 1024;

/// Identificador de uma sessão aberta (nunca reutilizado enquanto o app roda).
pub type SessionId = u64;

/// Como a sessão terminou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SessionEnd {
    /// Código de saída do shell/processo, se conhecido.
    pub code: Option<u32>,
    /// `true` se a conexão caiu (rede/keepalive), e não fim normal ou `close`.
    pub connection_lost: bool,
}

/// Destino da saída de **uma** sessão. A casca Tauri implementa com um `Channel`.
pub trait OutputSink: Send + Sync + 'static {
    /// Um lote de bytes crus, na ordem em que chegaram.
    fn output(&self, bytes: Vec<u8>);
    /// Fim da sessão; chamado uma vez, depois do último lote.
    fn exited(&self, end: SessionEnd);
}

/// Máximo de sessões abertas ao mesmo tempo (protege contra bug de UI abrindo em loop).
pub const MAX_SESSIONS: usize = 64;

/// Erros das operações do [`SessionManager`].
#[derive(Debug, Error)]
pub enum SessionError {
    /// Não há sessão aberta com esse id para esse dono (nunca existiu, já terminou
    /// ou pertence a outra janela).
    #[error("sessão não encontrada")]
    NotFound,
    /// Limite de sessões abertas atingido.
    #[error("limite de {max} sessões abertas atingido")]
    Limit { max: usize },
    /// `open` foi chamado fora de um runtime tokio.
    #[error("runtime assíncrono indisponível")]
    NoRuntime,
    /// Erro do transport da sessão.
    #[error(transparent)]
    Transport(#[from] TransportError),
}

/// Sessão registrada: quem é o dono (ex.: label da janela) e o transport.
struct Entry {
    owner: String,
    transport: Box<dyn Transport>,
}

type Sessions = Arc<Mutex<HashMap<SessionId, Entry>>>;

/// Guarda as sessões abertas e encaminha entrada, resize e fechamento.
///
/// Toda sessão tem um **dono** (na casca Tauri, o label da webview). Operações com
/// dono diferente se comportam como se a sessão não existisse. Assim uma página
/// recarregada ou outra janela não controla sessões que não abriu.
#[derive(Default)]
pub struct SessionManager {
    sessions: Sessions,
    last_id: AtomicU64,
}

impl std::fmt::Debug for SessionManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionManager")
            .field("sessions", &self.len())
            .finish()
    }
}

impl SessionManager {
    /// Cria um gerenciador vazio.
    pub fn new() -> Self {
        Self::default()
    }

    /// Confere se ainda cabe uma sessão. Chame **antes** de abrir o transport, para não
    /// criar um processo que seria recusado (o `open` confere de novo).
    pub fn ensure_capacity(&self) -> Result<(), SessionError> {
        if self.len() >= MAX_SESSIONS {
            Err(SessionError::Limit { max: MAX_SESSIONS })
        } else {
            Ok(())
        }
    }

    /// Registra uma sessão já aberta, em nome de `owner`, e sobe a task de lotes da saída.
    ///
    /// Precisa ser chamado dentro de um runtime tokio. Quando o transport termina,
    /// a sessão sai do mapa sozinha, depois de `sink.exited`. Se o limite foi atingido,
    /// o transport é descartado (o que encerra a sessão) e volta `Limit`.
    pub fn open(
        &self,
        owner: &str,
        transport: Box<dyn Transport>,
        events: Receiver<TransportEvent>,
        sink: Arc<dyn OutputSink>,
    ) -> Result<SessionId, SessionError> {
        let runtime = tokio::runtime::Handle::try_current().map_err(|_| SessionError::NoRuntime)?;
        let id = {
            let mut sessions = lock(&self.sessions);
            if sessions.len() >= MAX_SESSIONS {
                return Err(SessionError::Limit { max: MAX_SESSIONS });
            }
            let id = self.last_id.fetch_add(1, Ordering::Relaxed) + 1;
            sessions.insert(
                id,
                Entry {
                    owner: owner.to_owned(),
                    transport,
                },
            );
            id
        };

        let sessions = Arc::clone(&self.sessions);
        runtime.spawn(async move {
            batch_events(events, sink.as_ref()).await;
            lock(&sessions).remove(&id);
        });
        Ok(id)
    }

    /// Envia bytes digitados/colados para a sessão.
    pub fn write(&self, owner: &str, id: SessionId, data: &[u8]) -> Result<(), SessionError> {
        let sessions = lock(&self.sessions);
        Ok(owned(&sessions, owner, id)?.write(data)?)
    }

    /// Informa o novo tamanho do terminal.
    pub fn resize(
        &self,
        owner: &str,
        id: SessionId,
        cols: u16,
        rows: u16,
    ) -> Result<(), SessionError> {
        let sessions = lock(&self.sessions);
        Ok(owned(&sessions, owner, id)?.resize(cols, rows)?)
    }

    /// Encerra a sessão e a tira do mapa. Idempotente: id desconhecido (ou de outro
    /// dono) devolve `Ok` sem fazer nada.
    ///
    /// A saída que ainda estiver a caminho é entregue ao sink, seguida de `exited`.
    pub fn close(&self, owner: &str, id: SessionId) -> Result<(), SessionError> {
        let removed = {
            let mut sessions = lock(&self.sessions);
            match sessions.get(&id) {
                Some(entry) if entry.owner == owner => sessions.remove(&id),
                _ => None,
            }
        };
        if let Some(entry) = removed {
            entry.transport.close()?;
        }
        Ok(())
    }

    /// Encerra todas as sessões de um dono (ex.: a página daquela janela recarregou).
    /// Devolve quantas foram encerradas.
    pub fn close_owned_by(&self, owner: &str) -> usize {
        self.close_where(|entry| entry.owner == owner)
    }

    /// Encerra todas as sessões (ex.: o app está saindo). Devolve quantas foram encerradas.
    pub fn close_all(&self) -> usize {
        self.close_where(|_| true)
    }

    fn close_where(&self, mut pick: impl FnMut(&Entry) -> bool) -> usize {
        let removed: Vec<Entry> = {
            let mut sessions = lock(&self.sessions);
            let ids: Vec<SessionId> = sessions
                .iter()
                .filter(|(_, entry)| pick(entry))
                .map(|(id, _)| *id)
                .collect();
            ids.iter().filter_map(|id| sessions.remove(id)).collect()
        };
        // Fora do lock: `close` não bloqueia, mas não há motivo para segurar o mapa.
        for entry in &removed {
            let _ = entry.transport.close();
        }
        removed.len()
    }

    /// Se a sessão `id` ainda está aberta (de qualquer dono).
    pub fn is_open(&self, id: SessionId) -> bool {
        lock(&self.sessions).contains_key(&id)
    }

    /// Quantidade de sessões abertas.
    pub fn len(&self) -> usize {
        lock(&self.sessions).len()
    }

    /// `true` se não há sessão aberta.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Transport da sessão `id`, se ela existir e pertencer a `owner`.
fn owned<'a>(
    sessions: &'a HashMap<SessionId, Entry>,
    owner: &str,
    id: SessionId,
) -> Result<&'a dyn Transport, SessionError> {
    match sessions.get(&id) {
        Some(entry) if entry.owner == owner => Ok(entry.transport.as_ref()),
        _ => Err(SessionError::NotFound),
    }
}

/// Junta os eventos do transport em lotes e entrega ao sink, até o fim da sessão.
pub(crate) async fn batch_events(mut events: Receiver<TransportEvent>, sink: &dyn OutputSink) {
    let mut pending: Vec<u8> = Vec::new();
    let mut deadline: Option<Instant> = None;
    let mut connection_lost = false;

    loop {
        let event = match deadline {
            Some(at) => match timeout_at(at, events.recv()).await {
                Ok(event) => event,
                Err(_) => {
                    flush(&mut pending, sink);
                    deadline = None;
                    continue;
                }
            },
            None => events.recv().await,
        };

        match event {
            Some(TransportEvent::Output(bytes)) => {
                if bytes.is_empty() {
                    continue;
                }
                if pending.is_empty() {
                    deadline = Some(Instant::now() + BATCH_INTERVAL);
                }
                pending.extend_from_slice(&bytes);
                if pending.len() >= BATCH_MAX_BYTES {
                    flush(&mut pending, sink);
                    deadline = None;
                }
            }
            Some(TransportEvent::ConnectionLost) => connection_lost = true,
            Some(TransportEvent::Exited(code)) => {
                flush(&mut pending, sink);
                sink.exited(SessionEnd {
                    code,
                    connection_lost,
                });
                return;
            }
            // Transport sumiu sem avisar: trata como fim com código desconhecido.
            None => {
                flush(&mut pending, sink);
                sink.exited(SessionEnd {
                    code: None,
                    connection_lost,
                });
                return;
            }
        }
    }
}

fn flush(pending: &mut Vec<u8>, sink: &dyn OutputSink) {
    if !pending.is_empty() {
        sink.output(std::mem::take(pending));
    }
}

/// Trava o mutex mesmo se outra thread entrou em pânico com ele (o dado continua válido).
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
    use tokio::time::sleep;

    #[derive(Debug, PartialEq, Eq)]
    enum Recebido {
        Lote(Vec<u8>),
        Fim(Option<u32>),
        Caiu(Option<u32>),
    }

    struct SinkDeTeste(UnboundedSender<Recebido>);

    impl OutputSink for SinkDeTeste {
        fn output(&self, bytes: Vec<u8>) {
            let _ = self.0.send(Recebido::Lote(bytes));
        }
        fn exited(&self, end: SessionEnd) {
            let _ = self.0.send(if end.connection_lost {
                Recebido::Caiu(end.code)
            } else {
                Recebido::Fim(end.code)
            });
        }
    }

    fn sink() -> (Arc<SinkDeTeste>, UnboundedReceiver<Recebido>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (Arc::new(SinkDeTeste(tx)), rx)
    }

    /// Transport falso: registra o que recebe.
    #[derive(Default)]
    struct TransportFalso {
        escrito: Arc<Mutex<Vec<u8>>>,
        fechamentos: Arc<AtomicU64>,
    }

    impl Transport for TransportFalso {
        fn write(&self, data: &[u8]) -> Result<(), TransportError> {
            lock(&self.escrito).extend_from_slice(data);
            Ok(())
        }
        fn resize(&self, _: u16, _: u16) -> Result<(), TransportError> {
            Ok(())
        }
        fn close(&self) -> Result<(), TransportError> {
            self.fechamentos.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    const JANELA: &str = "main";

    /// Sessão falsa aberta: id, contador de `close` e o remetente de eventos.
    /// Guarde o remetente: se ele cair, a task de lotes vê o fim e tira a sessão do mapa.
    struct Falsa {
        id: SessionId,
        fechamentos: Arc<AtomicU64>,
        _eventos: mpsc::Sender<TransportEvent>,
    }

    fn abrir_falsa(manager: &SessionManager, dono: &str) -> Falsa {
        let transport = TransportFalso::default();
        let fechamentos = Arc::clone(&transport.fechamentos);
        let (tx, rx) = mpsc::channel(1);
        let (sink, _) = sink();
        let id = manager.open(dono, Box::new(transport), rx, sink).unwrap();
        Falsa {
            id,
            fechamentos,
            _eventos: tx,
        }
    }

    fn saida(bytes: &[u8]) -> TransportEvent {
        TransportEvent::Output(bytes.to_vec())
    }

    #[tokio::test(start_paused = true)]
    async fn bytes_proximos_saem_num_lote_so_depois_do_intervalo() {
        let (tx, rx) = mpsc::channel(16);
        let (sink, mut recebidos) = sink();
        tokio::spawn(async move { batch_events(rx, sink.as_ref()).await });

        tx.send(saida(b"ab")).await.unwrap();
        tx.send(saida(b"cd")).await.unwrap();
        sleep(BATCH_INTERVAL - Duration::from_millis(1)).await;
        assert!(recebidos.try_recv().is_err(), "enviou antes do intervalo");

        sleep(Duration::from_millis(2)).await;
        assert_eq!(
            recebidos.try_recv().unwrap(),
            Recebido::Lote(b"abcd".to_vec())
        );
        assert!(recebidos.try_recv().is_err(), "deveria ser um lote só");
    }

    #[tokio::test(start_paused = true)]
    async fn lote_cheio_sai_na_hora() {
        let (tx, rx) = mpsc::channel(16);
        let (sink, mut recebidos) = sink();
        tokio::spawn(async move { batch_events(rx, sink.as_ref()).await });

        tx.send(saida(&vec![b'x'; BATCH_MAX_BYTES])).await.unwrap();
        sleep(Duration::from_millis(1)).await; // bem antes do intervalo

        match recebidos.try_recv().unwrap() {
            Recebido::Lote(bytes) => assert_eq!(bytes.len(), BATCH_MAX_BYTES),
            outro => panic!("esperava lote, veio {outro:?}"),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn exited_entrega_o_pendente_antes_do_fim() {
        let (tx, rx) = mpsc::channel(16);
        let (sink, mut recebidos) = sink();
        let task = tokio::spawn(async move { batch_events(rx, sink.as_ref()).await });

        tx.send(saida(b"resto")).await.unwrap();
        tx.send(TransportEvent::Exited(Some(0))).await.unwrap();
        task.await.unwrap();

        assert_eq!(
            recebidos.try_recv().unwrap(),
            Recebido::Lote(b"resto".to_vec())
        );
        assert_eq!(recebidos.try_recv().unwrap(), Recebido::Fim(Some(0)));
    }

    #[tokio::test(start_paused = true)]
    async fn canal_fechado_sem_exited_vira_fim_desconhecido() {
        let (tx, rx) = mpsc::channel(16);
        let (sink, mut recebidos) = sink();
        let task = tokio::spawn(async move { batch_events(rx, sink.as_ref()).await });

        tx.send(saida(b"x")).await.unwrap();
        drop(tx);
        task.await.unwrap();

        assert_eq!(recebidos.try_recv().unwrap(), Recebido::Lote(b"x".to_vec()));
        assert_eq!(recebidos.try_recv().unwrap(), Recebido::Fim(None));
    }

    #[tokio::test(start_paused = true)]
    async fn queda_de_conexao_chega_no_fim() {
        let (tx, rx) = mpsc::channel(16);
        let (sink, mut recebidos) = sink();
        let task = tokio::spawn(async move { batch_events(rx, sink.as_ref()).await });

        tx.send(saida(b"x")).await.unwrap();
        tx.send(TransportEvent::ConnectionLost).await.unwrap();
        tx.send(TransportEvent::Exited(None)).await.unwrap();
        task.await.unwrap();

        assert_eq!(recebidos.try_recv().unwrap(), Recebido::Lote(b"x".to_vec()));
        assert_eq!(recebidos.try_recv().unwrap(), Recebido::Caiu(None));
    }

    #[test]
    fn open_fora_do_runtime_devolve_erro() {
        let manager = SessionManager::new();
        let (_tx, rx) = mpsc::channel(1);
        let (sink, _) = sink();
        let resultado = manager.open(JANELA, Box::new(TransportFalso::default()), rx, sink);
        assert!(matches!(resultado, Err(SessionError::NoRuntime)));
    }

    #[tokio::test]
    async fn id_desconhecido_devolve_not_found_e_close_e_idempotente() {
        let manager = SessionManager::new();

        assert!(matches!(
            manager.write(JANELA, 42, b"x"),
            Err(SessionError::NotFound)
        ));
        assert!(matches!(
            manager.resize(JANELA, 42, 80, 24),
            Err(SessionError::NotFound)
        ));
        manager.close(JANELA, 42).unwrap();
    }

    #[tokio::test]
    async fn encaminha_entrada_e_fecha_uma_vez() {
        let manager = SessionManager::new();
        let transport = TransportFalso::default();
        let escrito = Arc::clone(&transport.escrito);
        let fechamentos = Arc::clone(&transport.fechamentos);
        let (_tx, rx) = mpsc::channel(1);
        let (sink, _) = sink();

        let id = manager.open(JANELA, Box::new(transport), rx, sink).unwrap();
        manager.write(JANELA, id, b"show run\r").unwrap();
        manager.resize(JANELA, id, 120, 40).unwrap();
        manager.close(JANELA, id).unwrap();
        manager.close(JANELA, id).unwrap();

        assert_eq!(*lock(&escrito), b"show run\r".to_vec());
        // close + Drop do handle removido: o transport real trata as duas como idempotentes.
        assert!(fechamentos.load(Ordering::SeqCst) >= 1);
        assert!(manager.is_empty());
        assert!(matches!(
            manager.write(JANELA, id, b"x"),
            Err(SessionError::NotFound)
        ));
    }

    #[tokio::test]
    async fn sessao_sai_do_mapa_quando_termina_sozinha() {
        let manager = SessionManager::new();
        let (tx, rx) = mpsc::channel(4);
        let (sink, mut recebidos) = sink();

        let id = manager
            .open(JANELA, Box::new(TransportFalso::default()), rx, sink)
            .unwrap();
        assert_eq!(manager.len(), 1);

        tx.send(TransportEvent::Exited(Some(1))).await.unwrap();
        assert_eq!(recebidos.recv().await.unwrap(), Recebido::Fim(Some(1)));
        // A remoção acontece logo depois de `exited`, na mesma task.
        for _ in 0..100 {
            if manager.is_empty() {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert!(manager.is_empty(), "sessão {id} continuou no mapa");
    }

    #[test]
    fn debug_de_evento_nao_mostra_conteudo() {
        let texto = format!("{:?}", saida(b"senha123"));
        assert_eq!(texto, "Output(<8 bytes>)");
    }

    #[tokio::test]
    async fn outra_janela_nao_controla_a_sessao() {
        let manager = SessionManager::new();
        let Falsa {
            id,
            fechamentos,
            _eventos,
        } = abrir_falsa(&manager, "main");

        assert!(matches!(
            manager.write("outra", id, b"x"),
            Err(SessionError::NotFound)
        ));
        assert!(matches!(
            manager.resize("outra", id, 80, 24),
            Err(SessionError::NotFound)
        ));
        manager.close("outra", id).unwrap(); // Ok, mas não fecha nada
        assert_eq!(manager.len(), 1);
        assert_eq!(fechamentos.load(Ordering::SeqCst), 0);

        manager.write("main", id, b"x").unwrap();
    }

    #[tokio::test]
    async fn close_owned_by_fecha_so_as_do_dono() {
        let manager = SessionManager::new();
        let a = abrir_falsa(&manager, "main");
        let b = abrir_falsa(&manager, "main");
        let c = abrir_falsa(&manager, "outra");

        assert_eq!(manager.close_owned_by("main"), 2);

        assert_eq!(manager.len(), 1);
        assert!(a.fechamentos.load(Ordering::SeqCst) >= 1);
        assert!(b.fechamentos.load(Ordering::SeqCst) >= 1);
        assert_eq!(c.fechamentos.load(Ordering::SeqCst), 0);
        manager.write("outra", c.id, b"x").unwrap();
    }

    #[tokio::test]
    async fn close_all_esvazia_o_mapa() {
        let manager = SessionManager::new();
        let a = abrir_falsa(&manager, "main");
        let b = abrir_falsa(&manager, "outra");

        assert_eq!(manager.close_all(), 2);

        assert!(manager.is_empty());
        assert!(a.fechamentos.load(Ordering::SeqCst) >= 1);
        assert!(b.fechamentos.load(Ordering::SeqCst) >= 1);
    }

    #[tokio::test]
    async fn limite_de_sessoes() {
        let manager = SessionManager::new();
        let _abertas: Vec<Falsa> = (0..MAX_SESSIONS)
            .map(|_| abrir_falsa(&manager, JANELA))
            .collect();
        assert!(matches!(
            manager.ensure_capacity(),
            Err(SessionError::Limit { max: MAX_SESSIONS })
        ));

        let (_tx, rx) = mpsc::channel(1);
        let (sink, _) = sink();
        let resultado = manager.open(JANELA, Box::new(TransportFalso::default()), rx, sink);

        assert!(matches!(resultado, Err(SessionError::Limit { .. })));
        assert_eq!(manager.len(), MAX_SESSIONS);
    }
}

//! O que SSH e Telnet têm em comum depois de conectar: abrir a sessão em nome da webview e
//! identificar o equipamento pelo prompt.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rumvex_core::history::HistorySink;
use rumvex_core::prompt::{Detection, NameDetectingSink, TypedGuard, TypedTransport};
use rumvex_core::session::{OutputSink, SessionId, SessionManager};
use rumvex_core::transport::{Transport, TransportEvent};
use rumvex_store::{Id, NameOutcome, Store, normalize_address};
use serde::Serialize;
use tokio::sync::mpsc::Receiver;

use super::error::{CommandError, ErrorKind};
use super::history::{HistoryHub, HistoryStatusInfo};
use super::session::ChannelSink;
use crate::state::PageGenerations;

pub(crate) fn validate_port(port: Option<u16>, default: u16) -> Result<u16, CommandError> {
    match port.unwrap_or(default) {
        0 => Err(CommandError::invalid("porta")),
        p => Ok(p),
    }
}

pub(crate) fn validate_address(address: &str) -> Result<String, CommandError> {
    normalize_address(address).map_err(|_| CommandError::invalid("endereço"))
}

/// O que o prompt disse sobre o nome do equipamento, e a situação do histórico. Vai para a UI com os nomes dos eventos do
/// SSH (`SshEvent`), para a tela tratar os dois igual.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
pub enum NameEvent {
    /// Gravado como nome do host.
    #[serde(rename = "nameDetected")]
    Detected { name: String },
    /// Prompt genérico e host sem nome. `suggestion` = nome visto depois na mesma sessão.
    #[serde(rename = "nameNeeded")]
    Needed { suggestion: Option<String> },
    /// O prompt mudou e o nome salvo foi digitado.
    #[serde(rename = "nameDiffers")]
    Differs { saved: String, detected: String },
    /// Histórico de sessão: sinal na aba.
    #[serde(rename = "historyStatus")]
    History { status: HistoryStatusInfo },
}

/// Sink da sessão: entrega ao front e, se o host foi salvo, detecta o nome no prompt. `typed` é o
/// mesmo passado a [`open_session`]: o eco do que o usuário digita nunca vira nome.
///
/// Também guarda o histórico, se estiver ligado no host. `logged_in` = o login já passou (SSH); no
/// Telnet ele acontece na tela, e o histórico espera o primeiro prompt.
pub(crate) fn session_sink(
    base: ChannelSink,
    saved: Option<(Arc<Store>, Id)>,
    typed: &Arc<TypedGuard>,
    history: &HistoryHub,
    logged_in: bool,
    notify: impl Fn(NameEvent) + Send + Sync + 'static,
) -> Arc<dyn OutputSink> {
    let base: Arc<dyn OutputSink> = Arc::new(base);
    let Some((store, host_id)) = saved else {
        typed.release();
        return base;
    };
    let notify = Arc::new(notify);
    let status = Arc::clone(&notify);
    let tap = history.attach(host_id, logged_in, move |s| {
        status(NameEvent::History { status: s.into() });
    });
    let base = match &tap {
        Some(tap) => Arc::new(HistorySink::new(base, Arc::clone(tap))) as Arc<dyn OutputSink>,
        None => base,
    };
    let generic_seen = AtomicBool::new(false);
    let typed = Arc::clone(typed);
    Arc::new(NameDetectingSink::new(
        base,
        typed,
        move |found: Detection| {
            // `User>` tanto é prompt de fábrica quanto pedido de usuário: não libera o histórico.
            let logged_in = match &found {
                Detection::Name(_) => true,
                Detection::Generic(name) => !name.eq_ignore_ascii_case("user"),
                Detection::NotPrompt => false,
            };
            if let Some(tap) = &tap
                && logged_in
            {
                tap.arm();
            }
            let (name, generic) = match found {
                // Nome que aparece depois de um prompt genérico pode ser de outro equipamento
                // (telnet/ssh a partir deste): só sugere, nunca grava sozinho.
                Detection::Name(name) if generic_seen.load(Ordering::Relaxed) => {
                    if let Ok(host) = store.host(host_id)
                        && host.description.is_none()
                    {
                        notify(NameEvent::Needed {
                            suggestion: Some(name),
                        });
                    }
                    return;
                }
                Detection::Name(name) => (name, false),
                Detection::Generic(name) => {
                    generic_seen.store(true, Ordering::Relaxed);
                    (name, true)
                }
                Detection::NotPrompt => return,
            };
            // O store valida o nome (vem do equipamento remoto).
            match store.note_detected_name(host_id, &name, generic) {
                Ok(NameOutcome::Saved) => notify(NameEvent::Detected { name }),
                Ok(NameOutcome::NeedsName) => notify(NameEvent::Needed { suggestion: None }),
                Ok(NameOutcome::Differs { saved }) => notify(NameEvent::Differs {
                    saved,
                    detected: name,
                }),
                Ok(NameOutcome::Unchanged) | Err(_) => {}
            }
        },
    ))
}

/// Entrega a conexão ao `SessionManager`, a menos que a página tenha recarregado enquanto
/// conectava (`generation` = a de antes de conectar): ninguém mais veria a sessão.
#[allow(clippy::too_many_arguments)]
pub(crate) fn open_session(
    sessions: &SessionManager,
    pages: &PageGenerations,
    (owner, generation): (&str, u64),
    transport: Box<dyn Transport>,
    events: Receiver<TransportEvent>,
    sink: Arc<dyn OutputSink>,
    typed: Arc<TypedGuard>,
) -> Result<SessionId, CommandError> {
    let reloaded = || {
        CommandError::new(
            ErrorKind::Closed,
            "a página foi recarregada durante a conexão",
        )
    };
    if pages.current(owner) != generation {
        return Err(reloaded());
    }
    let transport = Box::new(TypedTransport::new(transport, typed));
    let session_id = sessions.open(owner, transport, events, sink)?;
    // A recarga pode ter acontecido entre a checagem acima e o `open` (o `on_page_load`
    // incrementa a geração antes de fechar as sessões da webview).
    if pages.current(owner) != generation {
        let _ = sessions.close(owner, session_id);
        return Err(reloaded());
    }
    Ok(session_id)
}

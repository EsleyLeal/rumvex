//! Integração: shell local real passando pelo `SessionManager` (só Windows na Fase 1).
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use rumvex_core::session::{OutputSink, SessionEnd, SessionManager};
use rumvex_core::transport::{LocalPtyTransport, LocalShell};
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio::time::timeout;

const LIMITE: Duration = Duration::from_secs(10);
const DSR: &[u8] = b"\x1b[6n";

enum Recebido {
    Lote(Vec<u8>),
    Fim(Option<u32>),
}

struct Sink(UnboundedSender<Recebido>);

impl OutputSink for Sink {
    fn output(&self, bytes: Vec<u8>) {
        let _ = self.0.send(Recebido::Lote(bytes));
    }
    fn exited(&self, end: SessionEnd) {
        assert!(
            !end.connection_lost,
            "shell local não tem conexão para cair"
        );
        let _ = self.0.send(Recebido::Fim(end.code));
    }
}

#[tokio::test]
async fn cmd_real_pelo_manager_entrega_lotes_e_fim() {
    let manager = SessionManager::new();
    let (pty, eventos) = LocalPtyTransport::spawn(LocalShell::Cmd, 80, 24).unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let id = manager
        .open("main", Box::new(pty), eventos, Arc::new(Sink(tx)))
        .unwrap();

    let mut saida = Vec::new();
    let mut respondeu_dsr = false;
    let codigo = timeout(LIMITE, async {
        while let Some(recebido) = rx.recv().await {
            match recebido {
                Recebido::Lote(bytes) => {
                    saida.extend_from_slice(&bytes);
                    // Papel do terminal (xterm.js no app): responder a posição do cursor.
                    if !respondeu_dsr && saida.windows(DSR.len()).any(|w| w == DSR) {
                        respondeu_dsr = true;
                        manager.write("main", id, b"\x1b[1;1R").unwrap();
                        manager
                            .write("main", id, b"echo rumvex-%OS%\r\nexit 5\r\n")
                            .unwrap();
                    }
                }
                Recebido::Fim(codigo) => return codigo,
            }
        }
        panic!("sink fechou sem fim");
    })
    .await
    .expect("sessão não terminou dentro do limite");

    let texto = String::from_utf8_lossy(&saida);
    assert!(texto.contains("rumvex-Windows_NT"), "saída: {texto:?}");
    assert_eq!(codigo, Some(5));
}

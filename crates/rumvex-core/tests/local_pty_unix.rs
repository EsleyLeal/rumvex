//! Integração do shell local com um processo real no Linux/macOS.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use rumvex_core::transport::{
    LocalPtyTransport, LocalShell, Transport, TransportError, TransportEvent,
};
use tokio::time::timeout;

#[tokio::test]
async fn roda_comando_e_devolve_o_codigo_de_saida() {
    let (pty, mut rx) = LocalPtyTransport::spawn(LocalShell::System, 100, 30).unwrap();
    pty.write(b"echo soma=$((40+2)); stty size; exit 7\n")
        .unwrap();
    let mut saida = Vec::new();
    let codigo = timeout(Duration::from_secs(10), async {
        while let Some(evento) = rx.recv().await {
            match evento {
                TransportEvent::Output(bytes) => saida.extend_from_slice(&bytes),
                TransportEvent::Exited(codigo) => return codigo,
                TransportEvent::ConnectionLost => panic!("shell local não emite ConnectionLost"),
            }
        }
        panic!("canal fechou sem Exited");
    })
    .await
    .expect("o shell não terminou");
    let saida = String::from_utf8_lossy(&saida);
    assert!(saida.contains("soma=42"), "{saida:?}");
    assert!(saida.contains("30 100"), "{saida:?}");
    assert_eq!(codigo, Some(7));
}

#[tokio::test]
async fn shells_do_windows_nao_abrem() {
    for shell in [LocalShell::PowerShell, LocalShell::Cmd, LocalShell::Wsl] {
        let erro = LocalPtyTransport::spawn(shell, 80, 24).unwrap_err();
        assert!(matches!(erro, TransportError::Unsupported));
    }
}

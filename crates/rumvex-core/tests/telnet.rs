//! Telnet contra um servidor TCP falso (sempre) e o telnetd de `test-infra/` (`--ignored`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use rumvex_core::prompt::PromptDetector;
use rumvex_core::transport::telnet::{
    MAX_WRITE, TelnetConnectError, TelnetOptions, TelnetTransport,
};
use rumvex_core::transport::{Transport, TransportError, TransportEvent};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::Receiver;
use tokio::time::timeout;

const PRAZO: Duration = Duration::from_secs(10);

async fn par() -> (TcpStream, TelnetTransport, Receiver<TransportEvent>) {
    let servidor = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut opcoes = TelnetOptions::new("127.0.0.1");
    opcoes.port = servidor.local_addr().unwrap().port();
    let (cliente, aceito) = tokio::join!(TelnetTransport::connect(opcoes), servidor.accept());
    let (transport, eventos) = cliente.unwrap();
    (aceito.unwrap().0, transport, eventos)
}

async fn proximo(eventos: &mut Receiver<TransportEvent>) -> Option<TransportEvent> {
    timeout(PRAZO, eventos.recv())
        .await
        .expect("evento a tempo")
}

async fn ler(servidor: &mut TcpStream, quantos: usize) -> Vec<u8> {
    let mut lido = vec![0; quantos];
    timeout(PRAZO, servidor.read_exact(&mut lido))
        .await
        .expect("bytes a tempo")
        .unwrap();
    lido
}

#[tokio::test]
async fn negocia_envia_tamanho_e_acompanha_o_resize() {
    let (mut servidor, transport, mut eventos) = par().await;
    // Antes do pedido de NAWS o tamanho não vai para a rede.
    transport.resize(100, 30).unwrap();
    transport.write(b"x").unwrap();
    assert_eq!(ler(&mut servidor, 1).await, b"x");

    servidor
        .write_all(&[255, 253, 31, b'l', b'o', b'g', b'i', b'n', b':'])
        .await
        .unwrap();
    assert_eq!(
        ler(&mut servidor, 12).await,
        [255, 251, 31, 255, 250, 31, 0, 100, 0, 30, 255, 240]
    );
    assert_eq!(
        proximo(&mut eventos).await,
        Some(TransportEvent::Output(b"login:".to_vec()))
    );
    transport.resize(120, 40).unwrap();
    assert_eq!(
        ler(&mut servidor, 9).await,
        [255, 250, 31, 0, 120, 0, 40, 255, 240]
    );
    transport.write(b"noc\r").unwrap();
    assert_eq!(ler(&mut servidor, 5).await, b"noc\r\n");
}

#[tokio::test]
async fn servidor_encerra_e_fim_normal() {
    let (servidor, transport, mut eventos) = par().await;
    drop(servidor);
    assert_eq!(
        proximo(&mut eventos).await,
        Some(TransportEvent::Exited(None))
    );
    assert_eq!(proximo(&mut eventos).await, None);
    assert!(matches!(transport.write(b"x"), Err(TransportError::Closed)));
}

#[tokio::test]
async fn queda_da_conexao_avisa_antes_do_fim() {
    let (servidor, _transport, mut eventos) = par().await;
    // Fecha com RST, como um equipamento que reiniciou.
    servidor.set_zero_linger().unwrap();
    drop(servidor);
    assert_eq!(
        proximo(&mut eventos).await,
        Some(TransportEvent::ConnectionLost)
    );
    assert_eq!(
        proximo(&mut eventos).await,
        Some(TransportEvent::Exited(None))
    );
}

#[tokio::test]
async fn close_duplo_encerra_sem_aviso_de_queda() {
    let (mut servidor, transport, mut eventos) = par().await;
    transport.close().unwrap();
    transport.close().unwrap();
    assert_eq!(
        proximo(&mut eventos).await,
        Some(TransportEvent::Exited(None))
    );
    let mut resto = Vec::new();
    timeout(PRAZO, servidor.read_to_end(&mut resto))
        .await
        .expect("o TCP foi encerrado")
        .unwrap();
    assert!(resto.is_empty());
}

#[tokio::test]
async fn close_interrompe_escrita_em_servidor_que_nao_le() {
    let (_servidor, transport, mut eventos) = par().await;
    let bloco = vec![b'a'; MAX_WRITE];
    while transport.write(&bloco).is_ok() {
        tokio::task::yield_now().await;
    }
    transport.close().unwrap();
    assert_eq!(
        proximo(&mut eventos).await,
        Some(TransportEvent::Exited(None))
    );
    assert!(matches!(
        transport.write(&vec![0; MAX_WRITE + 1]),
        Err(TransportError::TooLarge { .. })
    ));
}

#[tokio::test]
async fn porta_fechada_e_recusada() {
    let livre = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut opcoes = TelnetOptions::new("127.0.0.1");
    opcoes.port = livre.local_addr().unwrap().port();
    drop(livre);
    let erro = TelnetTransport::connect(opcoes).await.unwrap_err();
    // O Windows insiste ~2 s na porta fechada antes de recusar.
    assert_eq!(erro, TelnetConnectError::Refused);
}

/// Lê até o texto aparecer; devolve tudo o que chegou.
async fn ate(eventos: &mut Receiver<TransportEvent>, texto: &str) -> String {
    let mut tudo = String::new();
    while !tudo.contains(texto) {
        match proximo(eventos).await {
            Some(TransportEvent::Output(b)) => tudo.push_str(&String::from_utf8_lossy(&b)),
            outro => panic!("esperava {texto:?}, veio {outro:?} depois de {tudo:?}"),
        }
    }
    tudo
}

#[tokio::test]
#[ignore = "precisa de test-infra/up.ps1"]
async fn telnetd_real_login_nome_tamanho_e_saida() {
    let mut opcoes = TelnetOptions::new("127.0.0.1");
    opcoes.port = 2323;
    opcoes.cols = 132;
    opcoes.rows = 43;
    let (transport, mut eventos) = TelnetTransport::connect(opcoes).await.unwrap();

    ate(&mut eventos, "login:").await;
    transport.write(b"rumvex\r").unwrap();
    ate(&mut eventos, "Password:").await;
    transport.write(b"rumvex-teste\r").unwrap();
    let prompt = ate(&mut eventos, "$ ").await;
    assert!(!prompt.contains("rumvex-teste"), "senha não é ecoada");
    assert_eq!(
        PromptDetector::new().feed(prompt.as_bytes()).as_deref(),
        Some("SW-TESTE-LAB-001")
    );

    transport
        .write("stty size; echo coração\r".as_bytes())
        .unwrap();
    let saida = ate(&mut eventos, "\ncoração").await;
    assert!(saida.contains("43 132"), "{saida}");

    transport.write(b"exit\r").unwrap();
    loop {
        match proximo(&mut eventos).await {
            Some(TransportEvent::Output(_)) => {}
            fim => {
                assert_eq!(fim, Some(TransportEvent::Exited(None)));
                break;
            }
        }
    }
}

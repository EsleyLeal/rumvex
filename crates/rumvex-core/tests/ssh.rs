//! Testes do `SshTransport`.
//!
//! Os marcados com `#[ignore]` precisam do servidor de teste (`test-infra/up.ps1`):
//! `cargo test -p rumvex-core --test ssh -- --ignored`
//! Os outros usam um listener TCP local e rodam sempre.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rumvex_core::prompt::PromptDetector;
use rumvex_core::transport::ssh::{
    HostKey, HostKeyRejection, HostKeyVerifier, SshAuth, SshConnectError, SshOptions, SshTransport,
};
use rumvex_core::transport::{Transport, TransportError, TransportEvent};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::sync::mpsc::Receiver;
use tokio::time::timeout;
use zeroize::Zeroizing;

const MODERNO: u16 = 2222;
const LEGADO: u16 = 2223;
const SENHA: &str = "rumvex-teste";
const ESPERA: Duration = Duration::from_secs(15);

/// Verificador de teste: guarda as chaves vistas e devolve sempre a mesma decisão.
#[derive(Clone)]
struct Verificador {
    decisao: Result<(), HostKeyRejection>,
    vistas: Arc<Mutex<Vec<HostKey>>>,
}

impl Verificador {
    fn aceita() -> Self {
        Self::com(Ok(()))
    }
    fn com(decisao: Result<(), HostKeyRejection>) -> Self {
        Self {
            decisao,
            vistas: Arc::default(),
        }
    }
    fn vistas(&self) -> Vec<HostKey> {
        self.vistas.lock().unwrap().clone()
    }
}

impl HostKeyVerifier for Verificador {
    fn verify(
        &self,
        host: &str,
        port: u16,
        key: &HostKey,
    ) -> impl Future<Output = Result<(), HostKeyRejection>> + Send {
        assert_eq!(host, "127.0.0.1");
        assert!(port == MODERNO || port == LEGADO);
        self.vistas.lock().unwrap().push(key.clone());
        let decisao = self.decisao;
        async move { decisao }
    }
}

fn opcoes(port: u16, user: &str) -> SshOptions {
    let mut o = SshOptions::new("127.0.0.1", user);
    o.port = port;
    o
}

fn senha(s: &str) -> SshAuth {
    SshAuth::Password(Zeroizing::new(s.to_owned()))
}

async fn conectar(
    o: SshOptions,
    auth: SshAuth,
    v: Verificador,
) -> Result<(SshTransport, Receiver<TransportEvent>), SshConnectError> {
    timeout(ESPERA, SshTransport::connect(o, auth, v))
        .await
        .expect("connect não terminou a tempo")
}

/// Lê a saída até aparecer `texto`. Falha se a sessão acabar antes.
async fn esperar(rx: &mut Receiver<TransportEvent>, texto: &str) -> String {
    let mut acc = Vec::new();
    timeout(ESPERA, async {
        while let Some(ev) = rx.recv().await {
            match ev {
                TransportEvent::Output(b) => {
                    acc.extend(b);
                    if String::from_utf8_lossy(&acc).contains(texto) {
                        return;
                    }
                }
                TransportEvent::Exited(c) => panic!("sessão acabou ({c:?}) antes de {texto:?}"),
                TransportEvent::ConnectionLost => panic!("conexão caiu antes de {texto:?}"),
            }
        }
        panic!("canal fechou sem Exited");
    })
    .await
    .unwrap_or_else(|_| panic!("não apareceu {texto:?}: {}", String::from_utf8_lossy(&acc)));
    String::from_utf8_lossy(&acc).into_owned()
}

/// Consome até `Exited` e confere que é o último evento. Devolve o código e se houve
/// `ConnectionLost` (que precisa vir logo antes do `Exited`).
async fn fim(rx: &mut Receiver<TransportEvent>) -> (Option<u32>, bool) {
    timeout(ESPERA, async {
        let mut code = None;
        let mut saiu = false;
        let mut caiu = false;
        while let Some(ev) = rx.recv().await {
            assert!(!saiu, "evento depois de Exited");
            match ev {
                TransportEvent::Exited(c) => {
                    code = c;
                    saiu = true;
                }
                TransportEvent::ConnectionLost => {
                    assert!(!caiu, "ConnectionLost duplicado");
                    caiu = true;
                }
                TransportEvent::Output(_) => assert!(!caiu, "saída depois de ConnectionLost"),
            }
        }
        assert!(saiu, "canal fechou sem Exited");
        (code, caiu)
    })
    .await
    .expect("sessão não terminou a tempo")
}

/// Como [`fim`], exigindo que **não** tenha sido queda de conexão.
async fn ate_o_fim(rx: &mut Receiver<TransportEvent>) -> Option<u32> {
    let (code, caiu) = fim(rx).await;
    assert!(!caiu, "fim normal/close não pode virar ConnectionLost");
    code
}

/// Impressão digital da host key do container, pelo `ssh-keygen` do próprio servidor.
fn fingerprint_do_container(container: &str, arquivo: &str) -> String {
    let out = std::process::Command::new("docker")
        .args(["exec", container, "ssh-keygen", "-lf", arquivo])
        .output()
        .expect("docker exec");
    // "256 SHA256:xxxx root@host (ED25519)"
    String::from_utf8(out.stdout)
        .unwrap()
        .split_whitespace()
        .nth(1)
        .expect("saída do ssh-keygen")
        .to_owned()
}

// ---------- sem servidor de teste ----------

#[tokio::test]
async fn porta_fechada_e_recusada() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let mut o = opcoes(port, "x");
    o.connect_timeout = Duration::from_secs(3);
    let err = conectar(o, senha("x"), Verificador::aceita())
        .await
        .unwrap_err();
    assert!(matches!(err, SshConnectError::Refused), "{err:?}");
}

#[tokio::test]
async fn servidor_mudo_da_timeout() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    // Aceita o TCP e nunca responde.
    let _mudo = tokio::spawn(async move {
        let (_sock, _) = listener.accept().await.unwrap();
        std::future::pending::<()>().await;
    });
    let mut o = opcoes(port, "x");
    o.connect_timeout = Duration::from_millis(500);
    let err = conectar(o, senha("x"), Verificador::aceita())
        .await
        .unwrap_err();
    assert!(matches!(err, SshConnectError::Timeout), "{err:?}");
}

#[tokio::test]
async fn servico_que_nao_e_ssh_da_erro() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let _ = sock.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n").await;
    });
    let mut o = opcoes(port, "x");
    o.connect_timeout = Duration::from_secs(3);
    let err = conectar(o, senha("x"), Verificador::aceita())
        .await
        .unwrap_err();
    assert!(
        matches!(err, SshConnectError::Protocol(_) | SshConnectError::Timeout),
        "{err:?}"
    );
}

#[test]
fn debug_nao_mostra_segredos() {
    let s = format!("{:?}", senha("segredo-123"));
    assert!(!s.contains("segredo"), "{s}");
    let k = SshAuth::PrivateKey {
        key: Zeroizing::new("-----BEGIN chave-secreta".into()),
        passphrase: Some(Zeroizing::new("frase-secreta".into())),
    };
    let s = format!("{k:?}");
    assert!(!s.contains("secret"), "{s}");
}

// ---------- contra test-infra (Docker) ----------

#[tokio::test]
#[ignore = "precisa de test-infra/up.ps1"]
async fn senha_abre_shell_e_devolve_codigo_de_saida() {
    let v = Verificador::aceita();
    let (t, mut rx) = conectar(opcoes(MODERNO, "rumvex"), senha(SENHA), v.clone())
        .await
        .unwrap();
    t.write(b"hostname\n").unwrap();
    esperar(&mut rx, "LAB-SSH-01").await;
    t.write(b"exit 3\n").unwrap();
    assert_eq!(ate_o_fim(&mut rx).await, Some(3));

    // A chave entregue ao verificador é a do servidor, no formato do OpenSSH.
    let vistas = v.vistas();
    assert_eq!(vistas.len(), 1);
    assert_eq!(vistas[0].algorithm, "ssh-ed25519");
    assert_eq!(
        vistas[0].fingerprint,
        fingerprint_do_container("rumvex-test-ssh", "/etc/ssh/ssh_host_ed25519_key.pub")
    );
}

#[tokio::test]
#[ignore = "precisa de test-infra/up.ps1"]
async fn keyboard_interactive_quando_o_servidor_so_aceita_ele() {
    let (t, mut rx) = conectar(
        opcoes(MODERNO, "rumvex-kbd"),
        senha(SENHA),
        Verificador::aceita(),
    )
    .await
    .unwrap();
    t.write(b"whoami\n").unwrap();
    esperar(&mut rx, "rumvex-kbd\r\n").await;
    t.close().unwrap();
    ate_o_fim(&mut rx).await;
}

#[tokio::test]
#[ignore = "precisa de test-infra/up.ps1"]
async fn chave_privada_entra() {
    let arquivo = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-infra/ssh/keys/id_ed25519"
    );
    let key = Zeroizing::new(std::fs::read_to_string(arquivo).expect("rode test-infra/up.ps1"));
    let auth = SshAuth::PrivateKey {
        key,
        passphrase: None,
    };
    let (t, mut rx) = conectar(opcoes(MODERNO, "rumvex"), auth, Verificador::aceita())
        .await
        .unwrap();
    t.write(b"hostname\n").unwrap();
    esperar(&mut rx, "LAB-SSH-01").await;
    t.close().unwrap();
    ate_o_fim(&mut rx).await;
}

#[tokio::test]
#[ignore = "precisa de test-infra/up.ps1"]
async fn chave_privada_invalida() {
    let auth = SshAuth::PrivateKey {
        key: Zeroizing::new("isto não é uma chave".into()),
        passphrase: None,
    };
    let err = conectar(opcoes(MODERNO, "rumvex"), auth, Verificador::aceita())
        .await
        .unwrap_err();
    assert!(matches!(err, SshConnectError::InvalidKey), "{err:?}");
}

#[tokio::test]
#[ignore = "precisa de test-infra/up.ps1"]
async fn senha_errada_e_recusada() {
    for user in ["rumvex", "rumvex-kbd"] {
        let err = conectar(
            opcoes(MODERNO, user),
            senha("errada"),
            Verificador::aceita(),
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err, SshConnectError::AuthFailed),
            "{user}: {err:?}"
        );
    }
}

#[tokio::test]
#[ignore = "precisa de test-infra/up.ps1"]
async fn chave_nao_confirmada_nao_chega_ao_login() {
    let v = Verificador::com(Err(HostKeyRejection::NotTrusted));
    let err = conectar(opcoes(MODERNO, "rumvex"), senha(SENHA), v.clone())
        .await
        .unwrap_err();
    assert!(matches!(err, SshConnectError::HostKeyNotTrusted), "{err:?}");
    assert_eq!(v.vistas().len(), 1);
}

#[tokio::test]
#[ignore = "precisa de test-infra/up.ps1"]
async fn chave_mudada_bloqueia() {
    let v = Verificador::com(Err(HostKeyRejection::Changed));
    let err = conectar(opcoes(MODERNO, "rumvex"), senha(SENHA), v)
        .await
        .unwrap_err();
    assert!(matches!(err, SshConnectError::HostKeyChanged), "{err:?}");
}

#[tokio::test]
#[ignore = "precisa de test-infra/up.ps1"]
async fn resize_chega_ao_servidor() {
    let (t, mut rx) = conectar(
        opcoes(MODERNO, "rumvex"),
        senha(SENHA),
        Verificador::aceita(),
    )
    .await
    .unwrap();
    t.write(b"stty size\n").unwrap();
    esperar(&mut rx, "24 80").await;
    t.resize(132, 40).unwrap();
    t.write(b"stty size\n").unwrap();
    esperar(&mut rx, "40 132").await;
    t.close().unwrap();
    ate_o_fim(&mut rx).await;
}

#[tokio::test]
#[ignore = "precisa de test-infra/up.ps1"]
async fn close_duplo_e_escrita_depois_do_fim() {
    let (t, mut rx) = conectar(
        opcoes(MODERNO, "rumvex"),
        senha(SENHA),
        Verificador::aceita(),
    )
    .await
    .unwrap();
    t.close().unwrap();
    t.close().unwrap();
    assert_eq!(ate_o_fim(&mut rx).await, None);
    assert!(matches!(t.write(b"ls\n"), Err(TransportError::Closed)));
    t.close().unwrap();
}

#[tokio::test]
#[ignore = "precisa de test-infra/up.ps1"]
async fn queda_inesperada_encerra_a_sessao() {
    let (t, mut rx) = conectar(
        opcoes(MODERNO, "rumvex"),
        senha(SENHA),
        Verificador::aceita(),
    )
    .await
    .unwrap();
    // Mata o processo do sshd desta conexão: o TCP cai sem fechamento do canal.
    t.write(b"kill -9 $PPID\n").unwrap();
    assert_eq!(
        fim(&mut rx).await,
        (None, true),
        "queda precisa ser avisada"
    );
    assert!(matches!(t.write(b"ls\n"), Err(TransportError::Closed)));
}

#[tokio::test]
#[ignore = "precisa de test-infra/up.ps1"]
async fn equipamento_legado_sem_a_opcao_falha_com_algoritmo() {
    let err = conectar(
        opcoes(LEGADO, "rumvex"),
        senha(SENHA),
        Verificador::aceita(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, SshConnectError::NoCommonAlgorithm { .. }),
        "{err:?}"
    );
}

#[tokio::test]
#[ignore = "precisa de test-infra/up.ps1"]
async fn equipamento_legado_com_a_opcao_conecta() {
    let mut o = opcoes(LEGADO, "rumvex");
    o.legacy_algorithms = true;
    let v = Verificador::aceita();
    let (t, mut rx) = conectar(o, senha(SENHA), v.clone()).await.unwrap();
    t.write(b"hostname\n").unwrap();
    esperar(&mut rx, "LAB-SSH-02").await;
    t.close().unwrap();
    ate_o_fim(&mut rx).await;
    assert_eq!(v.vistas()[0].algorithm, "ssh-rsa");
    assert_eq!(
        v.vistas()[0].fingerprint,
        fingerprint_do_container("rumvex-test-ssh-legacy", "/etc/ssh/ssh_host_rsa_key.pub")
    );
}

#[tokio::test]
#[ignore = "precisa de test-infra/up.ps1"]
async fn modo_legado_ainda_prefere_algoritmos_modernos() {
    let mut o = opcoes(MODERNO, "rumvex");
    o.legacy_algorithms = true;
    let v = Verificador::aceita();
    let (t, mut rx) = conectar(o, senha(SENHA), v.clone()).await.unwrap();
    t.close().unwrap();
    ate_o_fim(&mut rx).await;
    // Mesmo com o legado ligado, a chave negociada continua Ed25519 (TOFU não muda).
    assert_eq!(v.vistas()[0].algorithm, "ssh-ed25519");
}

/// Verificador com defeito: entra em pânico. A conexão tem de falhar, não travar nem passar.
struct VerificadorQuebrado;

impl HostKeyVerifier for VerificadorQuebrado {
    async fn verify(
        &self,
        _host: &str,
        _port: u16,
        _key: &HostKey,
    ) -> Result<(), HostKeyRejection> {
        panic!("verificador com defeito")
    }
}

#[tokio::test]
#[ignore = "precisa de test-infra/up.ps1"]
async fn panico_no_verificador_bloqueia_a_conexao() {
    let r = timeout(
        ESPERA,
        SshTransport::connect(opcoes(MODERNO, "rumvex"), senha(SENHA), VerificadorQuebrado),
    )
    .await
    .expect("connect não terminou a tempo");
    assert!(r.is_err());
}

/// Quantos processos `sleep <marca>` o usuário de teste tem no servidor.
fn processos_no_servidor(marca: &str) -> usize {
    let out = std::process::Command::new("docker")
        .args(["exec", "rumvex-test-ssh", "pgrep", "-f", marca])
        .output()
        .expect("docker exec");
    String::from_utf8_lossy(&out.stdout).lines().count()
}

#[tokio::test]
#[ignore = "precisa de test-infra/up.ps1"]
async fn close_encerra_mesmo_com_escrita_travada() {
    let (t, mut rx) = conectar(
        opcoes(MODERNO, "rumvex"),
        senha(SENHA),
        Verificador::aceita(),
    )
    .await
    .unwrap();
    // Terminal cru e um processo que nunca lê: o sshd para de consumir e a janela SSH esgota.
    t.write(b"stty raw -echo; sleep 4242\n").unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(processos_no_servidor("sleep 4242"), 1);

    // Escreve até a fila encher: prova que a task escritora travou esperando a janela.
    let bloco = vec![b'a'; 64 * 1024];
    let travou = timeout(ESPERA, async {
        loop {
            match t.write(&bloco) {
                Ok(()) => tokio::task::yield_now().await,
                Err(TransportError::Busy) => return,
                Err(e) => panic!("{e:?}"),
            }
        }
    })
    .await;
    assert!(travou.is_ok(), "a fila nunca encheu");

    t.close().unwrap();
    ate_o_fim(&mut rx).await;
    // A conexão cai de verdade: o sshd encerra a sessão e o `sleep` some.
    let sumiu = timeout(ESPERA, async {
        while processos_no_servidor("sleep 4242") > 0 {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await;
    assert!(sumiu.is_ok(), "a sessão continuou viva no servidor");
}

#[tokio::test]
#[ignore = "precisa de test-infra/up.ps1"]
async fn detector_acha_o_nome_na_saida_real_do_ssh() {
    let (t, mut rx) = conectar(
        opcoes(MODERNO, "rumvex"),
        senha(SENHA),
        Verificador::aceita(),
    )
    .await
    .unwrap();
    let mut detector = PromptDetector::new();
    let nome = timeout(ESPERA, async {
        while let Some(ev) = rx.recv().await {
            if let TransportEvent::Output(bytes) = ev
                && let Some(nome) = detector.feed(&bytes)
            {
                return nome;
            }
        }
        panic!("sessão acabou sem prompt");
    })
    .await
    .expect("prompt não apareceu");
    assert_eq!(nome, "LAB-SSH-01");
    t.close().unwrap();
    ate_o_fim(&mut rx).await;
}

/// Verificador que só conta as chamadas e aceita.
#[derive(Clone, Default)]
struct Contador(Arc<std::sync::atomic::AtomicUsize>);

impl HostKeyVerifier for Contador {
    async fn verify(&self, _: &str, _: u16, _: &HostKey) -> Result<(), HostKeyRejection> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
}

/// Proxy TCP local que repassa na hora a identificação do servidor (`SSH-2.0-…`) e atrasa
/// todo o resto (troca de chaves lenta, como DH em equipamento antigo).
async fn proxy_kex_lento(destino: u16, atraso: Duration) -> u16 {
    use tokio::io::AsyncReadExt;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let porta = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (cliente, _) = listener.accept().await.unwrap();
        let servidor = tokio::net::TcpStream::connect(("127.0.0.1", destino))
            .await
            .unwrap();
        let (mut cr, mut cw) = cliente.into_split();
        let (mut sr, mut sw) = servidor.into_split();
        let ida = tokio::spawn(async move { tokio::io::copy(&mut cr, &mut sw).await });
        // Servidor → cliente: só a primeira linha agora; o resto depois do atraso.
        let mut lido = Vec::new();
        let mut buf = [0u8; 4096];
        let fim_da_linha = loop {
            let n = sr.read(&mut buf).await.unwrap();
            assert!(n > 0, "servidor fechou antes da identificação");
            lido.extend_from_slice(&buf[..n]);
            if let Some(i) = lido.iter().position(|&b| b == b'\n') {
                break i + 1;
            }
        };
        cw.write_all(&lido[..fim_da_linha]).await.unwrap();
        tokio::time::sleep(atraso).await;
        if cw.write_all(&lido[fim_da_linha..]).await.is_ok() {
            let _ = tokio::io::copy(&mut sr, &mut cw).await;
        }
        ida.abort();
    });
    porta
}

#[tokio::test]
#[ignore = "precisa de test-infra/up.ps1"]
async fn chave_que_chega_depois_do_timeout_nao_chega_ao_verificador() {
    // Revisão de segurança da etapa 6: o handshake do russh roda numa task própria que
    // sobrevive ao `connect`. A chave que chegar depois do timeout não pode abrir pergunta.
    let porta = proxy_kex_lento(MODERNO, Duration::from_secs(2)).await;
    let mut o = opcoes(porta, "rumvex");
    o.connect_timeout = Duration::from_millis(500);
    let v = Contador::default();
    let resultado = SshTransport::connect(o, senha(SENHA), v.clone()).await;
    assert!(
        matches!(resultado, Err(SshConnectError::Timeout)),
        "deveria dar timeout"
    );
    // Dá tempo de o servidor mostrar a chave para a task que ficou solta.
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(
        v.0.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "verificador chamado depois de o connect terminar"
    );
}

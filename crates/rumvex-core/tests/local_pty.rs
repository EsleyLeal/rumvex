//! Integração do shell local com processos reais (só Windows na Fase 1).
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use rumvex_core::transport::{
    LocalPtyTransport, LocalShell, MAX_WRITE, Transport, TransportError, TransportEvent,
};
use tokio::sync::mpsc::Receiver;
use tokio::time::timeout;

const LIMITE: Duration = Duration::from_secs(10);

/// Pergunta de posição do cursor (DSR) que o ConPTY manda ao abrir. Ele só roda o
/// shell depois da resposta; no app quem responde é o xterm.js, aqui é o teste.
const DSR: &[u8] = b"\x1b[6n";
const RESPOSTA_DSR: &[u8] = b"\x1b[1;1R";

fn tem_dsr(bytes: &[u8]) -> bool {
    bytes.windows(DSR.len()).any(|w| w == DSR)
}

/// Abre o shell e responde ao DSR inicial, como um terminal faria.
async fn abrir(shell: LocalShell) -> (LocalPtyTransport, Receiver<TransportEvent>) {
    let (pty, mut rx) = LocalPtyTransport::spawn(shell, 80, 24).unwrap();
    timeout(LIMITE, async {
        while let Some(evento) = rx.recv().await {
            if let TransportEvent::Output(bytes) = evento
                && tem_dsr(&bytes)
            {
                pty.write(RESPOSTA_DSR).unwrap();
                return;
            }
        }
        panic!("canal fechou antes do DSR");
    })
    .await
    .expect("ConPTY não pediu a posição do cursor");
    (pty, rx)
}

/// Consome eventos até `Exited`; devolve a saída (texto com perdas) e o código.
async fn ate_o_fim(rx: &mut Receiver<TransportEvent>) -> (String, Option<u32>) {
    let mut saida = Vec::new();
    let codigo = timeout(LIMITE, async {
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
    .unwrap_or_else(|_| {
        panic!(
            "sessão não terminou dentro do limite; saída: {:?}",
            String::from_utf8_lossy(&saida)
        )
    });
    (String::from_utf8_lossy(&saida).into_owned(), codigo)
}

#[tokio::test]
async fn processo_que_sai_sozinho_entrega_saida_e_codigo() {
    let (pty, mut rx) = abrir(LocalShell::Cmd).await;
    // %OS% expande para Windows_NT: separa a saída real do eco do que foi digitado.
    pty.write(b"echo rumvex-%OS%\r\nexit 7\r\n").unwrap();

    let (saida, codigo) = ate_o_fim(&mut rx).await;

    assert!(saida.contains("rumvex-Windows_NT"), "saída: {saida:?}");
    assert_eq!(codigo, Some(7));
}

#[tokio::test]
async fn close_duplo_e_idempotente() {
    let (pty, mut rx) = abrir(LocalShell::Cmd).await;

    pty.close().unwrap();
    pty.close().unwrap();

    ate_o_fim(&mut rx).await;
    pty.close().unwrap();
}

#[tokio::test]
async fn write_depois_do_fim_devolve_closed() {
    let (pty, mut rx) = abrir(LocalShell::Cmd).await;
    pty.write(b"exit\r\n").unwrap();

    ate_o_fim(&mut rx).await;

    assert!(matches!(pty.write(b"x"), Err(TransportError::Closed)));
    assert!(matches!(pty.resize(100, 30), Err(TransportError::Closed)));
}

#[tokio::test]
async fn descartar_o_handle_encerra_a_sessao() {
    let (pty, mut rx) = abrir(LocalShell::Cmd).await;
    drop(pty);

    ate_o_fim(&mut rx).await;
}

#[tokio::test]
async fn resize_com_sessao_aberta_funciona() {
    let (pty, mut rx) = abrir(LocalShell::Cmd).await;

    pty.resize(120, 40).unwrap();
    pty.resize(0, 0).unwrap(); // vira 1×1, sem erro
    pty.write(b"exit 0\r\n").unwrap();

    let (_, codigo) = ate_o_fim(&mut rx).await;
    assert_eq!(codigo, Some(0));
}

#[tokio::test]
async fn powershell_abre_e_executa() {
    let (pty, mut rx) = abrir(LocalShell::PowerShell).await;
    pty.write(b"Write-Output (\"rumvex-\" + \"ps\"); exit 3\r\n")
        .unwrap();

    let (saida, codigo) = ate_o_fim(&mut rx).await;

    assert!(saida.contains("rumvex-ps"), "saída: {saida:?}");
    assert_eq!(codigo, Some(3));
}

/// Precisa do WSL com uma distribuição instalada: rode com `cargo test -- --ignored`.
#[tokio::test]
#[ignore = "precisa do WSL instalado"]
async fn wsl_abre_na_pasta_pessoal_e_executa() {
    let (pty, mut rx) = abrir(LocalShell::Wsl).await;
    pty.write(b"echo \"rumvex-$((40+2))\" \"$PWD\" ; exit 3\n")
        .unwrap();

    let (saida, codigo) = ate_o_fim(&mut rx).await;

    assert!(saida.contains("rumvex-42"), "saída: {saida:?}");
    assert!(
        !saida.contains("/mnt/c"),
        "abre na pasta do Linux: {saida:?}"
    );
    assert_eq!(codigo, Some(3));
}

#[tokio::test]
async fn write_acima_do_limite_devolve_too_large() {
    let (pty, mut rx) = abrir(LocalShell::Cmd).await;

    let grande = vec![b'a'; MAX_WRITE + 1];
    assert!(matches!(
        pty.write(&grande),
        Err(TransportError::TooLarge { max: MAX_WRITE })
    ));

    pty.close().unwrap();
    ate_o_fim(&mut rx).await;
}

#[tokio::test]
async fn close_encerra_mesmo_com_fila_de_entrada_cheia() {
    let (pty, mut rx) = abrir(LocalShell::Cmd).await;
    // Enquanto o ping roda, o cmd não lê o que é digitado.
    pty.write(b"ping -t 127.0.0.1\r\n").unwrap();

    let bloco = vec![b'x'; MAX_WRITE];
    let mut ocupado = false;
    for _ in 0..10_000 {
        match pty.write(&bloco) {
            Ok(()) => {}
            Err(TransportError::Busy) => {
                ocupado = true;
                break;
            }
            Err(e) => panic!("erro inesperado: {e}"),
        }
    }
    assert!(ocupado, "a fila de entrada deveria encher e devolver Busy");

    pty.close().unwrap();
    ate_o_fim(&mut rx).await;
}

/// Lê eventos até achar `PID=<número>` na saída.
async fn esperar_pid(rx: &mut Receiver<TransportEvent>) -> u32 {
    let mut saida = String::new();
    timeout(LIMITE, async {
        while let Some(evento) = rx.recv().await {
            let TransportEvent::Output(bytes) = evento else {
                panic!("sessão terminou antes do PID; saída: {saida:?}");
            };
            saida.push_str(&String::from_utf8_lossy(&bytes));
            for (i, _) in saida.match_indices("PID=") {
                let digitos: String = saida[i + 4..]
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                if let Ok(pid) = digitos.parse() {
                    return pid;
                }
            }
        }
        panic!("canal fechou sem PID");
    })
    .await
    .expect("PID não apareceu")
}

fn processo_vivo(pid: u32) -> bool {
    let saida = std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&saida.stdout).contains(&format!("\"{pid}\""))
}

#[tokio::test]
async fn fechar_a_sessao_nao_deixa_processo_filho_orfao() {
    let (pty, mut rx) = abrir(LocalShell::PowerShell).await;
    pty.write(
        b"$p = Start-Process ping -ArgumentList '-t','127.0.0.1' -NoNewWindow -PassThru; \
          Write-Output ('PID=' + $p.Id)\r\n",
    )
    .unwrap();
    let pid = esperar_pid(&mut rx).await;
    assert!(processo_vivo(pid), "o ping deveria estar rodando");

    pty.close().unwrap();
    ate_o_fim(&mut rx).await;
    tokio::time::sleep(Duration::from_secs(1)).await;

    let sobrou = processo_vivo(pid);
    if sobrou {
        // Não deixar lixo na máquina de quem roda os testes.
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .output();
    }
    assert!(
        !sobrou,
        "ping (PID {pid}) sobreviveu ao fechamento da sessão"
    );
}

//! Arquivo da chave privada SSH: valida o caminho, lê e lista os da pasta `.ssh`.
//!
//! O caminho vem da tela, então: só arquivo local, absoluto, pequeno e com cara de chave. O
//! conteúdo vai direto para `Zeroizing` e para o login; nunca volta para a tela nem para o log.

use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use tauri::{AppHandle, Manager};
use zeroize::Zeroizing;

use super::error::{CommandError, ErrorKind};
use crate::state::blocking;

/// Chave privada tem poucos KB. Acima disto, não é uma.
const MAX_KEY_FILE: u64 = 64 * 1024;
/// Máximo de chaves listadas (e de arquivos olhados na pasta).
const MAX_LISTED: usize = 50;
const MAX_SCANNED: usize = 500;

fn invalid(message: &str) -> CommandError {
    CommandError::new(ErrorKind::InvalidKey, message)
}

/// Caminho como o usuário colou (o "Copiar como caminho" do Windows põe aspas). Recusa caminho de
/// rede: só de abrir `\\servidor\pasta`, o Windows manda o login da máquina ao servidor.
/// Unidade mapeada (`Z:`) passa: o Windows já entrou naquele servidor.
pub fn key_path(typed: &str) -> Result<PathBuf, CommandError> {
    let path = PathBuf::from(typed.trim().trim_matches('"').trim());
    let local = match path.components().next() {
        #[cfg(windows)]
        Some(Component::Prefix(prefix)) => {
            matches!(prefix.kind(), std::path::Prefix::Disk(_))
        }
        #[cfg(not(windows))]
        Some(Component::RootDir) => true,
        _ => false,
    };
    if local && path.is_absolute() && path.to_str().is_some_and(|p| p.len() <= 1024) {
        Ok(path)
    } else {
        Err(invalid(
            "informe o caminho completo do arquivo da chave, por exemplo na pasta .ssh; caminho de rede não é aceito",
        ))
    }
}

/// Começo de um arquivo de chave privada (OpenSSH, PEM ou PuTTY).
fn looks_like_key(start: &[u8]) -> bool {
    let start = String::from_utf8_lossy(start);
    let line = start.trim_start().lines().next().unwrap_or("");
    line.starts_with("PuTTY-User-Key-File-")
        || (line.starts_with("-----BEGIN ") && line.contains("PRIVATE KEY"))
}

/// Lê a chave privada. Bloqueia (disco): chamar fora da thread assíncrona.
pub fn read_key(path: &Path) -> Result<Zeroizing<String>, CommandError> {
    let missing = || invalid("não foi possível abrir o arquivo da chave");
    // Antes de abrir: no Linux, abrir um pipe nomeado esperaria para sempre.
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        return Err(missing());
    }
    let file = File::open(path).map_err(|_| missing())?;
    let meta = file.metadata().map_err(|_| missing())?;
    if !meta.is_file() {
        return Err(missing());
    }
    let not_key = || {
        invalid(
            "este arquivo não é uma chave privada (o .pub é a chave pública: escolha o arquivo sem .pub)",
        )
    };
    if meta.len() > MAX_KEY_FILE {
        return Err(not_key());
    }
    // Capacidade certa desde o início: o `Vec` não realoca e não deixa cópia sem zerar.
    let mut bytes = Zeroizing::new(Vec::with_capacity(MAX_KEY_FILE as usize + 1));
    file.take(MAX_KEY_FILE)
        .read_to_end(&mut bytes)
        .map_err(|_| missing())?;
    let text = std::str::from_utf8(&bytes).map_err(|_| not_key())?;
    if !looks_like_key(text.as_bytes()) {
        return Err(not_key());
    }
    Ok(Zeroizing::new(text.to_owned()))
}

/// Chaves privadas de uma pasta, pelo começo de cada arquivo.
fn list_keys(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut keys: Vec<String> = entries
        .flatten()
        .take(MAX_SCANNED)
        // `file_type` não segue link: arquivo de fora da pasta não entra na lista.
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
        .filter(|entry| entry.metadata().is_ok_and(|m| m.len() <= MAX_KEY_FILE))
        .filter(|entry| {
            let mut start = Zeroizing::new(Vec::with_capacity(65));
            File::open(entry.path())
                .and_then(|file| file.take(64).read_to_end(&mut start))
                .is_ok_and(|_| looks_like_key(&start))
        })
        .filter_map(|entry| entry.path().to_str().map(str::to_owned))
        .take(MAX_LISTED)
        .collect();
    keys.sort();
    keys
}

/// Chaves privadas em `~/.ssh`, para escolher na tela. Só os caminhos.
#[tauri::command]
pub async fn ssh_key_files(app: AppHandle) -> Result<Vec<String>, CommandError> {
    let Ok(home) = app.path().home_dir() else {
        return Ok(Vec::new());
    };
    blocking(move || Ok(list_keys(&home.join(".ssh")))).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----\nteste\n";

    fn pasta(nome: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rumvex-key-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn so_aceita_caminho_local_e_completo() {
        #[cfg(windows)]
        let (bom, ruins) = (
            r"C:\Users\teste\.ssh\id_ed25519",
            [
                r"\\192.0.2.1\chaves\id",
                "//192.0.2.1/chaves/id",
                r"\\?\UNC\192.0.2.1\chaves\id",
                r"\\.\pipe\x",
                "C:id",
                r"\id",
            ],
        );
        #[cfg(not(windows))]
        let (bom, ruins) = (
            "/home/teste/.ssh/id_ed25519",
            ["~/.ssh/id", "./id", "id", "../id", "C:/id", "file:///id"],
        );
        assert_eq!(key_path(bom).unwrap(), PathBuf::from(bom));
        assert_eq!(
            key_path(&format!(" \"{bom}\" ")).unwrap(),
            PathBuf::from(bom)
        );
        for ruim in ruins.into_iter().chain(["", "id_rsa"]) {
            assert!(key_path(ruim).is_err(), "{ruim}");
        }
    }

    #[test]
    fn le_so_chave_privada_e_o_erro_nao_mostra_o_caminho() {
        let dir = pasta("le");
        std::fs::write(dir.join("id"), KEY).unwrap();
        assert_eq!(read_key(&dir.join("id")).unwrap().as_str(), KEY);
        std::fs::write(dir.join("id.pub"), "ssh-ed25519 AAAA teste").unwrap();
        std::fs::write(dir.join("grande"), format!("{KEY}{}", "x".repeat(70_000))).unwrap();
        for ruim in ["id.pub", "grande", "nao-existe", "."] {
            let erro = read_key(&dir.join(ruim)).unwrap_err();
            assert_eq!(erro.kind, ErrorKind::InvalidKey, "{ruim}");
            assert!(!erro.message.contains("rumvex-key"), "{}", erro.message);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn lista_so_as_chaves_privadas() {
        let dir = pasta("lista");
        std::fs::write(dir.join("id_b"), KEY).unwrap();
        std::fs::write(dir.join("a.ppk"), "PuTTY-User-Key-File-3: ssh-ed25519\n").unwrap();
        std::fs::write(dir.join("id_b.pub"), "ssh-ed25519 AAAA").unwrap();
        std::fs::write(dir.join("known_hosts"), "192.0.2.1 ssh-ed25519 AAAA").unwrap();
        let nomes: Vec<String> = list_keys(&dir)
            .iter()
            .map(|p| Path::new(p).file_name().unwrap().to_str().unwrap().into())
            .collect();
        assert_eq!(nomes, ["a.ppk", "id_b"]);
        assert!(list_keys(&dir.join("nao-existe")).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

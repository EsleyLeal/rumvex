//! Atualização do app: o backend confere se há versão nova, baixa, confere a assinatura e
//! instala. A tela só pergunta e mostra o progresso: ela não tem acesso ao plugin.

use std::sync::Mutex;
use std::time::Duration;

use rumvex_core::session::SessionManager;

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, State, Url, Webview};
use tauri_plugin_updater::{Update, UpdaterExt};

use super::error::{CommandError, ErrorKind};
use super::history::HistoryHub;

/// Tamanho máximo das notas mostradas na tela.
const MAX_NOTES: usize = 4000;
/// Prazo da verificação: proxy que aceita e não responde não trava as próximas.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
/// Prazo do download inteiro do instalador.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
/// Só baixa instalador publicado no repositório de versões (o `latest.json` não escolhe outro
/// servidor, que veria o IP de cada PC ou mandaria um arquivo enorme).
const DOWNLOAD_PREFIX: &str = "/EsleyLeal/rumvex-releases/releases/download/";

/// Versão encontrada na última verificação: "Instalar" instala exatamente essa.
#[derive(Default)]
pub struct PendingUpdate(Mutex<Option<Update>>);

impl PendingUpdate {
    fn set(&self, update: Option<Update>) {
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = update;
    }

    fn take(&self) -> Option<Update> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }
}

/// Versão nova disponível.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub current_version: String,
    /// Novidades (texto puro, cortado).
    pub notes: Option<String>,
}

/// Progresso do download, de 0 a 100 (`None` = tamanho desconhecido).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum UpdateProgress {
    Downloading { percent: Option<u8> },
    Installing,
}

/// Atualizar é só pela janela principal (as extras só têm abas).
fn main_only(webview: &Webview) -> Result<(), CommandError> {
    if webview.label() == "main" {
        Ok(())
    } else {
        Err(CommandError::new(
            ErrorKind::Unsupported,
            "atualize pela janela principal",
        ))
    }
}

fn unavailable() -> CommandError {
    CommandError::new(
        ErrorKind::Unreachable,
        "não foi possível verificar atualizações agora",
    )
}

/// Caracteres que mudam a direção do texto ou ficam invisíveis (disfarçam o que se lê).
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

/// Notas da versão: texto puro, sem controle (fora quebra de linha e tab) nem invisíveis.
fn notes(body: Option<String>) -> Option<String> {
    body.map(|text| {
        text.chars()
            .filter(|c| *c == '\n' || *c == '\t' || !(c.is_control() || is_invisible(*c)))
            .take(MAX_NOTES)
            .collect::<String>()
    })
    .filter(|text| !text.trim().is_empty())
}

/// Endereço do instalador anunciado: só HTTPS no GitHub, no repositório de versões.
fn allowed_download(url: &Url) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some("github.com")
        && url.port().is_none()
        && url.path().starts_with(DOWNLOAD_PREFIX)
}

/// Procura versão nova. `null` = já está na mais nova. Sem internet (ou endereço bloqueado),
/// devolve erro: a tela não mostra nada na verificação automática.
#[tauri::command]
pub async fn update_check(
    app: AppHandle,
    webview: Webview,
    pending: State<'_, PendingUpdate>,
) -> Result<Option<UpdateInfo>, CommandError> {
    main_only(&webview)?;
    // No Linux a versão nova é instalada à mão (.deb).
    if cfg!(target_os = "linux") {
        return Err(CommandError::new(
            ErrorKind::Unsupported,
            "no Linux, baixe a versão nova e instale por cima",
        ));
    }
    let updater = app
        .updater_builder()
        .timeout(CHECK_TIMEOUT)
        .build()
        .map_err(|_| unavailable())?;
    let update = updater.check().await.map_err(|_| unavailable())?;
    let info = update.as_ref().map(|u| UpdateInfo {
        version: u.version.clone(),
        current_version: u.current_version.clone(),
        notes: notes(u.body.clone()),
    });
    pending.set(update);
    Ok(info)
}

fn install_failed() -> CommandError {
    // Download, assinatura ou instalador: sem detalhe na tela (pode ter caminho do usuário).
    CommandError::new(
        ErrorKind::Internal,
        "não foi possível instalar a atualização (nada foi alterado)",
    )
}

/// Baixa e instala a versão encontrada por `update_check`, a mesma que o usuário viu
/// (`version`). A assinatura é conferida antes de instalar (o plugin não deixa desligar). No
/// Windows o app fecha para o instalador rodar e o instalador abre o app de novo.
#[tauri::command]
pub async fn update_install(
    app: AppHandle,
    webview: Webview,
    pending: State<'_, PendingUpdate>,
    sessions: State<'_, SessionManager>,
    history: State<'_, HistoryHub>,
    version: String,
    on_progress: Channel<UpdateProgress>,
) -> Result<(), CommandError> {
    main_only(&webview)?;
    let mut update = pending.take().ok_or_else(|| {
        CommandError::new(ErrorKind::NotFound, "nenhuma atualização para instalar")
    })?;
    if update.version != version {
        return Err(CommandError::new(
            ErrorKind::Conflict,
            "a versão disponível mudou: verifique de novo",
        ));
    }
    if !allowed_download(&update.download_url) {
        return Err(install_failed());
    }
    update.timeout = Some(DOWNLOAD_TIMEOUT);
    let mut received: u64 = 0;
    // Último progresso mandado: só avisa a tela quando muda (no máximo ~100 mensagens).
    let mut last: Option<Option<u8>> = None;
    let bytes = update
        .download(
            |chunk, total| {
                received = received.saturating_add(chunk as u64);
                let percent = total.filter(|t| *t > 0).map(|t| {
                    u8::try_from((received.saturating_mul(100) / t).min(100)).unwrap_or(100)
                });
                if last != Some(percent) {
                    last = Some(percent);
                    let _ = on_progress.send(UpdateProgress::Downloading { percent });
                }
            },
            || {
                let _ = on_progress.send(UpdateProgress::Installing);
            },
        )
        .await
        .map_err(|_| install_failed())?;
    // Assinatura já conferida no download. No Windows o `install` encerra o processo sem passar
    // pelo `RunEvent::Exit`: encerra as sessões antes, como na saída normal.
    sessions.close_all();
    history.finish_all();
    update.install(bytes).map_err(|_| install_failed())?;
    app.restart();
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn so_baixa_do_repositorio_de_versoes() {
        let ok = |u: &str| allowed_download(&Url::parse(u).unwrap());
        assert!(ok(
            "https://github.com/EsleyLeal/rumvex-releases/releases/download/v0.1.0-beta.2/Rumvex_0.1.0-beta.2_x64-setup.exe"
        ));
        assert!(!ok(
            "http://github.com/EsleyLeal/rumvex-releases/releases/download/v1/x.exe"
        ));
        assert!(!ok(
            "https://github.com.evil.example/EsleyLeal/rumvex-releases/releases/download/v1/x.exe"
        ));
        assert!(!ok(
            "https://github.com:8443/EsleyLeal/rumvex-releases/releases/download/v1/x.exe"
        ));
        assert!(!ok(
            "https://github.com/Outro/rumvex-releases/releases/download/v1/x.exe"
        ));
        assert!(!ok(
            "https://example.com/EsleyLeal/rumvex-releases/releases/download/v1/x.exe"
        ));
        assert!(!ok(
            "https://user@github.com.example/EsleyLeal/rumvex-releases/releases/download/v1/x.exe"
        ));
    }

    #[test]
    fn notas_sem_controle_nem_invisiveis() {
        let n = notes(Some(
            "Novidades\r\n- busca\u{202E}moc.exe\u{1b}[31m\tok".into(),
        ))
        .unwrap();
        assert_eq!(n, "Novidades\n- buscamoc.exe[31m\tok");
        assert_eq!(notes(Some("  \n ".into())), None);
        assert_eq!(
            notes(Some("a".repeat(5000))).unwrap().chars().count(),
            MAX_NOTES
        );
    }
}

/// A configuração do atualizador é lida ao iniciar: inválida, o app nem abre. Confere aqui o
/// que vai no instalador (endereço, chave, proteções).
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod config_tests {
    use tauri_plugin_updater::Config;

    #[test]
    fn configuracao_do_atualizador_e_segura() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        let updater = conf["plugins"]["updater"].clone();
        let config: Config = serde_json::from_value(updater).expect("plugins.updater válido");
        assert!(!config.pubkey.trim().is_empty());
        assert_eq!(config.endpoints.len(), 1);
        for url in &config.endpoints {
            assert_eq!(url.scheme(), "https");
            assert_eq!(url.host_str(), Some("github.com"));
            assert!(url.path().starts_with("/EsleyLeal/rumvex-releases/"));
        }
        assert!(config.require_signed_version);
        assert!(!config.allow_downgrades);
        assert!(!config.dangerous_insecure_transport_protocol);
        assert!(!config.dangerous_accept_invalid_certs);
        assert!(!config.dangerous_accept_invalid_hostnames);
    }
}

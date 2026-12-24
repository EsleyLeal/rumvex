//! Chat do Claude (claude.ai) numa janela isolada, lado a lado com o Rumvex.
//!
//! A janela `chat-claude` não está em nenhuma capability: o site não chama comando nenhum do
//! Rumvex (sessões, hosts, cofre). O endereço é fixo aqui (a tela só pede "abrir"); a janela
//! só navega no Claude e no login (ver `navigation.rs`); pop-ups só para esses endereços.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::webview::{
    DownloadEvent, NewWindowResponse, PageLoadEvent, PermissionKind, PermissionResponse,
};
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, Runtime, State, Url, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder,
};

use super::error::{CommandError, ErrorKind};

/// Rótulo da janela do chat (fora de `main` e `win-*`: sem permissões).
pub const LABEL: &str = "chat-claude";
/// Pop-ups do chat (ex.: login do Google): janelas do Tauri, presas às mesmas regras.
pub const POPUP_PREFIX: &str = "chat-claude-popup-";
/// Perfil próprio do navegador do chat: login, cookies e permissões do Claude separados do app.
const PROFILE: [u8; 16] = *b"rumvex-chat-v001";

/// No Linux o `profile_identifier` não tem efeito: o que separa os dados do chat é a pasta.
#[cfg(target_os = "linux")]
fn profile_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_local_data_dir()
        .ok()
        .map(|dir| dir.join("chat"))
}
const CHAT_URL: &str = "https://claude.ai/new";
/// Largura da janela (px lógicos), encostada na direita do monitor.
const WIDTH: f64 = 520.0;

/// Endereços que a janela do chat pode abrir: Claude, Anthropic e o login do Google. Só HTTPS,
/// porta padrão.
pub fn is_chat_url(url: &Url) -> bool {
    if url.scheme() != "https" || url.port().is_some() {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    host == "claude.ai"
        || host.ends_with(".claude.ai")
        // Login do Google; a versão .com.br aparece depois do código por SMS.
        || host == "accounts.google.com"
        || host == "accounts.google.com.br"
}

/// Fecha os pop-ups do chat. Ao fim do login a página pede `window.close()`, mas o WebView2
/// só derruba o conteúdo e deixa a moldura da janela em branco; quem fecha a janela é o app.
/// Roda fora do callback (thread própria) para não fechar janela dentro de um evento dela.
fn close_popups<R: Runtime>(app: &AppHandle<R>, delay: std::time::Duration) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        for (label, window) in app.webview_windows() {
            if label.starts_with(POPUP_PREFIX) {
                let _ = window.close();
            }
        }
    });
}

/// Janela do chat ou um pop-up dele (mesmas regras de navegação).
pub fn is_chat_label(label: &str) -> bool {
    label == LABEL || label.starts_with(POPUP_PREFIX)
}

/// Avisos do chat para a tela do Rumvex.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ChatEvent {
    /// Arquivo baixado no chat (só o nome; a tela não recebe caminho).
    #[serde(rename_all = "camelCase")]
    Downloaded { id: u32, name: String },
}

/// Estado do chat: para onde mandar avisos e os downloads feitos (para "Mostrar na pasta").
#[derive(Default)]
pub struct ChatState {
    events: Mutex<Option<Channel<ChatEvent>>>,
    downloads: Mutex<Vec<PathBuf>>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Nome do arquivo para mostrar: só o nome, sem controle nem invisíveis, até 120 caracteres.
fn display_name(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    name.chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}'))
        .take(120)
        .collect()
}

/// Download pedido pelo chat: sempre na pasta Downloads do usuário (nunca abre sozinho).
fn on_download<R: Runtime>(app: &AppHandle<R>, event: DownloadEvent<'_>) -> bool {
    let Ok(downloads) = app.path().download_dir() else {
        return false;
    };
    match event {
        DownloadEvent::Requested { destination, .. } => {
            let Some(name) = destination.file_name().map(ToOwned::to_owned) else {
                return false;
            };
            if destination.parent() != Some(downloads.as_path()) {
                *destination = downloads.join(name);
            }
            true
        }
        DownloadEvent::Finished { path, success, .. } => {
            let Some(path) =
                path.filter(|path| success && path.parent() == Some(downloads.as_path()))
            else {
                return true;
            };
            let state = app.state::<ChatState>();
            let name = display_name(&path);
            let id = {
                let mut list = lock(&state.downloads);
                list.push(path);
                u32::try_from(list.len() - 1).unwrap_or(u32::MAX)
            };
            if let Some(channel) = lock(&state.events).as_ref() {
                let _ = channel.send(ChatEvent::Downloaded { id, name });
            }
            true
        }
        _ => true,
    }
}

/// Permissões do navegador no chat: nada liberado. Ler a área de transferência fica com o
/// aviso padrão (colar com Ctrl+V não precisa dele); microfone, câmera etc. são recusados.
fn on_permission(kind: PermissionKind) -> PermissionResponse {
    match kind {
        PermissionKind::ClipboardRead => PermissionResponse::Default,
        _ => PermissionResponse::Deny,
    }
}

static POPUPS: AtomicU32 = AtomicU32::new(0);

/// Pop-up pedido pelo chat (ex.: login do Google): vira uma janela do Tauri com as mesmas
/// regras (navegação, perfil, permissões), em vez da janela solta do WebView2.
fn open_popup<R: Runtime>(
    app: &AppHandle<R>,
    url: &Url,
    features: tauri::webview::NewWindowFeatures,
) -> NewWindowResponse<R> {
    if !is_chat_url(url) {
        #[cfg(debug_assertions)]
        eprintln!(
            "[chat] pop-up recusado: {}://{}",
            url.scheme(),
            url.host_str().unwrap_or("-")
        );
        return NewWindowResponse::Deny;
    }
    let label = format!("{POPUP_PREFIX}{}", POPUPS.fetch_add(1, Ordering::Relaxed));
    let Ok(blank) = Url::parse("about:blank") else {
        return NewWindowResponse::Deny;
    };
    let built = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(blank))
        .window_features(features)
        .title("Login — Claude")
        .profile_identifier(PROFILE)
        .general_autofill_enabled(false)
        .disable_drag_drop_handler()
        .on_permission_request(|_, kind| on_permission(kind))
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_download(|_, _| false)
        // Voltou ao Claude dentro do pop-up: o login terminou (a página só avisa a janela do
        // chat e pede para fechar). Dá um tempo para o aviso chegar e fecha.
        .on_page_load(|window, payload| {
            if payload.event() == PageLoadEvent::Finished
                && payload
                    .url()
                    .host_str()
                    .is_some_and(|host| host == "claude.ai" || host.ends_with(".claude.ai"))
            {
                close_popups(window.app_handle(), std::time::Duration::from_secs(3));
            }
        })
        .build();
    match built {
        Ok(window) => NewWindowResponse::Create { window },
        Err(_) => NewWindowResponse::Deny,
    }
}

/// Como a janela principal estava antes de abrir o chat (para voltar ao fechar).
struct Previous {
    maximized: bool,
    position: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
}

static PREVIOUS: Mutex<Option<Previous>> = Mutex::new(None);

fn previous() -> std::sync::MutexGuard<'static, Option<Previous>> {
    PREVIOUS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Põe a janela com o tamanho de fora (com borda e título) pedido.
fn place(window: &WebviewWindow, x: i32, y: i32, width: u32, height: u32) {
    let (Ok(outer), Ok(inner)) = (window.outer_size(), window.inner_size()) else {
        return;
    };
    let border_w = outer.width.saturating_sub(inner.width);
    let border_h = outer.height.saturating_sub(inner.height);
    let _ = window.set_size(PhysicalSize::new(
        width.saturating_sub(border_w),
        height.saturating_sub(border_h),
    ));
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

/// Abre (ou traz para a frente) o chat do Claude, lado a lado com o Rumvex: a principal vai
/// para a esquerda e o chat para a direita. O chat fica preso à principal (sempre na frente dela,
/// minimiza junto), então clicar no terminal não o esconde.
#[tauri::command]
pub async fn chat_open(
    app: AppHandle,
    state: State<'_, ChatState>,
    on_event: Channel<ChatEvent>,
) -> Result<(), CommandError> {
    // Avisos (downloads) vão para a janela que abriu ou reabriu o chat por último.
    *lock(&state.events) = Some(on_event);
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return Ok(());
    }
    let failed = || CommandError::new(ErrorKind::Internal, "não foi possível abrir o chat");
    let url = Url::parse(CHAT_URL).map_err(|_| failed())?;
    let main = app.get_webview_window("main").ok_or_else(failed)?;

    let popup_app = app.clone();
    let download_app = app.clone();
    let builder = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::External(url));
    // Sempre na frente do Rumvex (não dos outros programas) e minimiza junto.
    #[cfg(windows)]
    let builder = builder.owner(&main).map_err(|_| failed())?;
    #[cfg(target_os = "linux")]
    let builder = builder
        .transient_for(&main)
        .map_err(|_| failed())?
        .data_directory(profile_dir(&app).ok_or_else(failed)?);
    let chat = builder
        .title("Claude — Rumvex")
        .min_inner_size(380.0, 400.0)
        .visible(false)
        // Perfil próprio e sem preenchimento automático compartilhado com o app.
        .profile_identifier(PROFILE)
        .general_autofill_enabled(false)
        // Arrastar arquivo (ex.: áudio) para dentro do chat. Só nesta janela: as do terminal
        // continuam recusando qualquer arquivo solto.
        .disable_drag_drop_handler()
        .on_permission_request(|_, kind| on_permission(kind))
        .on_download(move |_, event| on_download(&download_app, event))
        .on_new_window(move |url, features| open_popup(&popup_app, &url, features))
        // A janela do chat recarregou (ex.: entrou na conta): pop-up de login que sobrou fecha.
        .on_page_load(|window, payload| {
            if payload.event() == PageLoadEvent::Finished {
                close_popups(window.app_handle(), std::time::Duration::ZERO);
            }
        })
        .build()
        .map_err(|_| failed())?;

    // Lado a lado na área útil do monitor da principal.
    if let Ok(Some(monitor)) = main.current_monitor() {
        let area = monitor.work_area();
        let (ax, ay) = (area.position.x, area.position.y);
        let (aw, ah) = (area.size.width, area.size.height);
        let wanted = (WIDTH * monitor.scale_factor()) as u32;
        let chat_w = wanted.min(aw / 2);
        let main_w = aw - chat_w;

        *previous() = Some(Previous {
            maximized: main.is_maximized().unwrap_or(false),
            position: main.outer_position().unwrap_or_default(),
            size: main.outer_size().unwrap_or_default(),
        });
        let _ = main.unmaximize();
        place(&main, ax, ay, main_w, ah);
        place(&chat, ax + main_w as i32, ay, chat_w, ah);
    }
    let _ = chat.show();
    let _ = chat.set_focus();
    Ok(())
}

/// Mostra o arquivo baixado: Explorer com ele selecionado ou, no Linux, a pasta dele. A tela manda só o número do download;
/// o caminho vem da lista do backend (nunca da tela) e o arquivo nunca é aberto.
#[tauri::command]
pub fn chat_show_download(state: State<'_, ChatState>, id: u32) -> Result<(), CommandError> {
    let path = usize::try_from(id)
        .ok()
        .and_then(|index| lock(&state.downloads).get(index).cloned())
        .ok_or_else(|| CommandError::new(ErrorKind::NotFound, "download não encontrado"))?;
    if !path.is_file() {
        return Err(CommandError::new(
            ErrorKind::NotFound,
            "o arquivo não está mais na pasta",
        ));
    }
    #[cfg(windows)]
    let mut command = {
        let mut command = std::process::Command::new("explorer.exe");
        command.arg(format!("/select,{}", path.display()));
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(path.parent().unwrap_or(&path));
        command
    };
    command
        .spawn()
        .map(|_| ())
        .map_err(|_| CommandError::new(ErrorKind::Internal, "não foi possível abrir a pasta"))
}

/// O chat fechou: a principal volta como estava.
pub fn restore_main(app: &AppHandle) {
    let Some(before) = previous().take() else {
        return;
    };
    let Some(main) = app.get_webview_window("main") else {
        return;
    };
    if before.maximized {
        let _ = main.maximize();
    } else {
        place(
            &main,
            before.position.x,
            before.position.y,
            before.size.width,
            before.size.height,
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// O isolamento depende disto: nenhuma capability pode valer para a janela do chat.
    #[test]
    fn janela_do_chat_sem_permissao_nenhuma() {
        let caps: serde_json::Value =
            serde_json::from_str(include_str!("../../capabilities/default.json")).unwrap();
        let windows = caps["windows"].as_array().unwrap();
        for pattern in windows {
            let pattern = pattern.as_str().unwrap();
            let matches = match pattern.strip_suffix('*') {
                Some(prefix) => LABEL.starts_with(prefix),
                None => pattern == LABEL,
            };
            assert!(
                !matches,
                "a capability {pattern} vale para a janela do chat"
            );
        }
        assert!(
            caps.get("remote").is_none(),
            "capability liberada para site remoto"
        );
    }

    #[test]
    fn popups_seguem_as_regras_do_chat() {
        assert!(is_chat_label("chat-claude"));
        assert!(is_chat_label("chat-claude-popup-3"));
        assert!(!is_chat_label("main"));
        assert!(!is_chat_label("win-0"));
        assert!(!is_chat_label("chat-claudex"));
    }

    #[test]
    fn nome_do_download_sem_caractere_estranho() {
        assert_eq!(display_name(Path::new("C:/D/oi.txt")), "oi.txt");
        assert_eq!(display_name(Path::new("C:/D/a\u{202e}txt.exe")), "atxt.exe");
        assert_eq!(display_name(Path::new("C:/D/x\u{7}y.txt")), "xy.txt");
    }

    #[test]
    fn chat_so_abre_claude_e_login() {
        for ok in [
            "https://claude.ai/new",
            "https://claude.ai/login",
            "https://accounts.google.com.br/",
            "https://accounts.google.com/o/oauth2/auth",
        ] {
            assert!(is_chat_url(&Url::parse(ok).unwrap()), "{ok}");
        }
        for ruim in [
            "http://claude.ai/",
            "https://claude.ai:8443/",
            "https://claude.ai.example.com/",
            "https://evilclaude.ai/",
            "https://google.com/",
            "https://accounts.google.com.evil.example/",
            "https://accounts.google.com.br.evil.example/",
            "https://www.anthropic.com/",
            "https://tauri.localhost/",
            "javascript:alert(1)",
            "file:///C:/x.html",
        ] {
            assert!(!is_chat_url(&Url::parse(ruim).unwrap()), "{ruim}");
        }
    }
}

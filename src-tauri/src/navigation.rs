//! A janela só mostra o próprio app. Um link solto na janela (ou qualquer outro jeito de trocar
//! de página) não abre site nenhum: uma página remota dentro da janela "Rumvex" serviria para
//! phishing, e as sessões abertas ficariam sem tela.

use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Runtime, Url};

use crate::commands::chat;

/// Origem do app empacotado (Windows usa `http://tauri.localhost`; outros, `tauri://localhost`)
/// e, só em desenvolvimento, o servidor do Vite.
fn is_app(url: &Url) -> bool {
    let packaged = matches!(
        (url.scheme(), url.host_str(), url.port()),
        ("tauri", Some("localhost"), None) | ("http" | "https", Some("tauri.localhost"), None)
    );
    let dev = cfg!(debug_assertions)
        && url.scheme() == "http"
        && url.host_str() == Some("localhost")
        && url.port() == Some(1420);
    packaged || dev
}

/// Recusa navegar para fora do app. A janela do chat (teste) só navega no Claude e no login.
pub fn guard<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("navigation-guard")
        .on_navigation(|webview, url| {
            if chat::is_chat_label(webview.label()) {
                let ok = chat::is_chat_url(url);
                // TESTE (só em desenvolvimento): mostra o que o chat tentou abrir e foi recusado,
                // só tipo e domínio (nunca o caminho, que pode ter dados).
                #[cfg(debug_assertions)]
                if !ok {
                    eprintln!(
                        "[chat] navegação recusada: {}://{}",
                        url.scheme(),
                        url.host_str().unwrap_or("-")
                    );
                }
                ok
            } else {
                is_app(url)
            }
        })
        .build()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn so_navega_dentro_do_app() {
        for ok in [
            "http://tauri.localhost/",
            "http://tauri.localhost/index.html",
            "tauri://localhost/",
        ] {
            assert!(is_app(&Url::parse(ok).unwrap()), "{ok}");
        }
        for ruim in [
            "https://example.com/",
            "http://tauri.localhost.example.com/",
            "http://tauri.localhost:8080/",
            "file:///C:/Users/x/arquivo.html",
            "javascript:alert(1)",
            "http://localhost:1421/",
        ] {
            assert!(!is_app(&Url::parse(ruim).unwrap()), "{ruim}");
        }
    }
}

//! Janelas extras ("Abrir em nova janela"): cada uma com suas abas, para pôr um equipamento em
//! cada monitor. A janela nova abre a conexão de novo (não move a sessão da aba). O alvo fica
//! guardado aqui até a janela nova pedir; nada passa pela URL.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State, Webview, WebviewUrl, WebviewWindowBuilder};

use rumvex_store::normalize_address;

use super::error::{CommandError, ErrorKind};

/// Prefixo das janelas extras (o mesmo nas capabilities).
pub const EXTRA_PREFIX: &str = "win-";
/// Janelas extras abertas ao mesmo tempo (bug de tela em loop não enche a área de trabalho).
const MAX_EXTRA: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Ssh,
    Telnet,
}

/// O que a janela nova abre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WindowTarget {
    pub protocol: Protocol,
    pub address: String,
    pub port: u16,
}

/// Alvo de cada janela extra, até ela pedir (uma vez).
#[derive(Default)]
pub struct PendingWindows {
    next: AtomicU32,
    targets: Mutex<HashMap<String, WindowTarget>>,
}

impl PendingWindows {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, WindowTarget>> {
        self.targets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Janela fechou antes de pedir o alvo.
    pub fn forget(&self, label: &str) {
        self.lock().remove(label);
    }

    /// Checa o limite e guarda o alvo no mesmo lock: com o comando `async`, dois pedidos
    /// seguidos não passam juntos pela checagem. Conta as janelas extras abertas mais as que
    /// ainda estão nascendo (sem repetir a que já existe e ainda não pediu o alvo).
    fn reserve(
        &self,
        open: impl IntoIterator<Item = String>,
        target: WindowTarget,
    ) -> Result<String, CommandError> {
        let mut targets = self.lock();
        let mut labels: HashSet<String> = open
            .into_iter()
            .filter(|label| label.starts_with(EXTRA_PREFIX))
            .collect();
        labels.extend(targets.keys().cloned());
        if labels.len() >= MAX_EXTRA {
            return Err(CommandError::new(
                ErrorKind::Limit,
                "muitas janelas abertas: feche alguma antes",
            ));
        }
        let label = format!(
            "{EXTRA_PREFIX}{}",
            self.next.fetch_add(1, Ordering::Relaxed)
        );
        targets.insert(label.clone(), target);
        Ok(label)
    }
}

/// Valida o alvo como a conexão rápida: endereço só com os caracteres permitidos, porta > 0.
fn checked(target: WindowTarget) -> Result<WindowTarget, CommandError> {
    let address = normalize_address(&target.address)?;
    if target.port == 0 {
        return Err(CommandError::invalid("porta"));
    }
    Ok(WindowTarget { address, ..target })
}

/// Abre uma janela nova do Rumvex que conecta em `target`.
///
/// `async` de propósito: no Windows, criar janela num comando síncrono pode travar o app
/// (aviso da documentação do `WebviewWindowBuilder::new`).
#[tauri::command]
pub async fn window_open(
    app: AppHandle,
    pending: State<'_, PendingWindows>,
    target: WindowTarget,
) -> Result<(), CommandError> {
    let target = checked(target)?;
    let title = format!("Rumvex — {}", target.address);
    let label = pending.reserve(app.webview_windows().into_keys(), target)?;
    let builder = WebviewWindowBuilder::new(&app, &label, WebviewUrl::App("index.html".into()))
        .title(title)
        .inner_size(1200.0, 800.0)
        .min_inner_size(640.0, 400.0)
        .disable_drag_drop_handler();
    // Igual à principal (`browserAcceleratorKeys: false`): F5/Ctrl+R vão ao terminal. Só existe
    // no Windows.
    #[cfg(windows)]
    let builder = builder.browser_accelerator_keys(false);
    if builder.build().is_err() {
        pending.forget(&label);
        return Err(CommandError::new(
            ErrorKind::Internal,
            "não foi possível abrir a janela",
        ));
    }
    Ok(())
}

/// O que esta janela deve abrir (só a janela extra, só uma vez).
#[tauri::command]
pub fn window_target(webview: Webview, pending: State<'_, PendingWindows>) -> Option<WindowTarget> {
    pending.lock().remove(webview.label())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn target(address: &str, port: u16) -> WindowTarget {
        WindowTarget {
            protocol: Protocol::Ssh,
            address: address.into(),
            port,
        }
    }

    #[test]
    fn alvo_validado_como_na_conexao_rapida() {
        assert_eq!(
            checked(target(" 192.0.2.1 ", 22)).unwrap().address,
            "192.0.2.1"
        );
        assert!(checked(target("-oProxyCommand=x", 22)).is_err());
        assert!(checked(target("192.0.2.1;calc", 22)).is_err());
        assert!(checked(target("192.0.2.1", 0)).is_err());
    }

    #[test]
    fn limite_conta_abertas_e_nascendo_sem_repetir() {
        let pending = PendingWindows::default();
        let open = || vec!["main".to_string(), "win-99".to_string()];
        // win-99 aberta; as reservas novas somam até o teto.
        for _ in 0..MAX_EXTRA - 1 {
            pending.reserve(open(), target("192.0.2.1", 22)).unwrap();
        }
        assert!(pending.reserve(open(), target("192.0.2.1", 22)).is_err());
        // Janela que já existe e ainda não pediu o alvo conta uma vez só.
        let pending = PendingWindows::default();
        let label = pending
            .reserve(Vec::new(), target("192.0.2.1", 22))
            .unwrap();
        for _ in 0..MAX_EXTRA - 1 {
            pending
                .reserve(vec![label.clone()], target("192.0.2.1", 22))
                .unwrap();
        }
        assert!(
            pending
                .reserve(vec![label.clone()], target("192.0.2.1", 22))
                .is_err()
        );
        // Fechar libera a vaga.
        pending.forget(&label);
        assert!(pending.reserve(Vec::new(), target("192.0.2.1", 22)).is_ok());
    }

    #[test]
    fn pedido_recusa_campo_extra() {
        let json = r#"{"protocol":"ssh","address":"192.0.2.1","port":22,"url":"https://x"}"#;
        assert!(serde_json::from_str::<WindowTarget>(json).is_err());
        let json = r#"{"protocol":"rdp","address":"192.0.2.1","port":22}"#;
        assert!(serde_json::from_str::<WindowTarget>(json).is_err());
    }
}

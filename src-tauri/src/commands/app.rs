use serde::Serialize;

/// Informações básicas do app, usadas pela UI (e para validar o caminho IPC → core).
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: &'static str,
    pub version: &'static str,
    pub core_version: &'static str,
}

#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        name: "Rumvex",
        version: env!("CARGO_PKG_VERSION"),
        core_version: rumvex_core::VERSION,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_info_usa_versao_do_core() {
        let info = app_info();
        assert_eq!(info.name, "Rumvex");
        assert_eq!(info.core_version, rumvex_core::VERSION);
    }
}

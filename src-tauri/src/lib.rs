//! Casca Tauri do Rumvex: só traduz IPC ⇄ `rumvex-core`. Sem regra de negócio aqui.

mod commands;
mod navigation;
mod state;

use std::sync::Arc;

use rumvex_core::session::SessionManager;
use rumvex_core::transport::ssh::tofu::PendingPrompts;
use tauri::webview::PageLoadEvent;
use tauri::{Manager, RunEvent, WindowEvent};

use commands::history::HistoryHub;
use state::{ConnectSlots, PageGenerations, StoreState, TelnetSessions, secret_service};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(navigation::guard())
        // Atualização: só o backend usa (a tela não tem permissão do plugin).
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(commands::update::PendingUpdate::default())
        .manage(commands::window::PendingWindows::default())
        .manage(commands::chat::ChatState::default())
        .manage(SessionManager::new())
        .manage(Arc::new(PendingPrompts::new()))
        .manage(PageGenerations::default())
        .manage(ConnectSlots::default())
        .manage(TelnetSessions::default())
        // Banco na pasta **local** (não Roaming) do usuário: não viaja com o perfil.
        .setup(|app| {
            let dir = app.path().app_local_data_dir().ok();
            // Migração única: traz o banco da pasta antiga (quando o app tinha outro nome).
            let migrated = match &dir {
                Some(dir) => crate::state::migrate_legacy_db(dir),
                None => false,
            };
            let service = secret_service(&app.config().identifier);
            let store = match &dir {
                Some(dir) => StoreState::open(dir, service),
                None => StoreState::unavailable(),
            };
            // Acabou de migrar o banco: traz também as senhas do cofre do nome antigo.
            if migrated && let Ok(store) = store.get() {
                crate::state::migrate_legacy_secrets(&store, service);
            }
            if !store.is_available() {
                // Sem detalhe (caminho do usuário). O terminal local segue funcionando.
                eprintln!("Rumvex: banco de sessões salvas indisponível");
            }
            app.manage(HistoryHub::open(store.get().ok(), dir));
            app.manage(store);
            Ok(())
        })
        // Página (re)carregando: as sessões abertas pela página anterior ficariam órfãs,
        // sem ninguém para ver a saída nem fechar. Encerra as daquela webview, recusa as
        // perguntas de host key dela e invalida conexões SSH ainda em andamento.
        .on_page_load(|webview, payload| {
            if payload.event() == PageLoadEvent::Started {
                let label = webview.label();
                webview.state::<PageGenerations>().bump(label);
                webview
                    .state::<Arc<PendingPrompts>>()
                    .cancel_owned_by(label);
                webview.state::<SessionManager>().close_owned_by(label);
            }
        })
        // Janela fechada: encerra as sessões dela (como ao recarregar a página). A principal
        // fechando fecha o app inteiro, com as janelas extras.
        .on_window_event(|window, event| {
            if let WindowEvent::Destroyed = event {
                let label = window.label();
                if label == commands::chat::LABEL {
                    commands::chat::restore_main(window.app_handle());
                    return;
                }
                if commands::chat::is_chat_label(label) {
                    return;
                }
                if label == "main" {
                    window.app_handle().exit(0);
                    return;
                }
                window.state::<PageGenerations>().bump(label);
                window.state::<Arc<PendingPrompts>>().cancel_owned_by(label);
                window.state::<SessionManager>().close_owned_by(label);
                window
                    .state::<commands::window::PendingWindows>()
                    .forget(label);
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app::app_info,
            commands::session::session_open_local,
            commands::session::session_write,
            commands::session::session_resize,
            commands::session::session_close,
            commands::ssh::ssh_prepare,
            commands::ssh::session_open_ssh,
            commands::ssh::ssh_host_key_answer,
            commands::key_file::ssh_key_files,
            commands::telnet::session_open_telnet,
            commands::telnet::session_send_login,
            commands::serial::serial_list_ports,
            commands::serial::session_open_serial,
            commands::hosts::sessions_tree,
            commands::hosts::folder_create,
            commands::hosts::folder_rename,
            commands::hosts::folder_delete,
            commands::hosts::host_set_description,
            commands::hosts::host_move,
            commands::hosts::host_set_credential,
            commands::hosts::host_set_legacy_algorithms,
            commands::hosts::host_delete,
            commands::hosts::credential_update,
            commands::hosts::credential_forget_password,
            commands::hosts::credential_create,
            commands::hosts::credential_set_secret,
            commands::hosts::credential_forget_enable,
            commands::hosts::credential_set_telnet,
            commands::hosts::credential_set_after_login,
            commands::hosts::credential_group_create,
            commands::hosts::credential_group_rename,
            commands::hosts::credential_group_delete,
            commands::hosts::credential_set_group,
            commands::hosts::credential_duplicate,
            commands::backup::backup_save,
            commands::update::update_check,
            commands::update::update_install,
            commands::window::window_open,
            commands::chat::chat_open,
            commands::chat::chat_show_download,
            commands::window::window_target,
            commands::hosts::credential_delete,
            commands::hosts::credentials_export,
            commands::hosts::credentials_import,
            commands::hosts::host_shortcut_add,
            commands::hosts::host_shortcut_remove,
            commands::hosts::public_routers_add,
            commands::hosts::tree_reorder,
            commands::hosts::host_key_forget,
            commands::hosts::hosts_import_preview,
            commands::hosts::hosts_import,
            commands::hosts::hosts_export,
            commands::hosts::hosts_file_open,
            commands::hosts::host_resolve_name,
            commands::mac::mac_lookup,
            commands::history::history_list,
            commands::history::history_set_enabled,
            commands::history::history_read,
            commands::history::history_delete,
            commands::history::history_delete_all,
        ])
        .build(tauri::generate_context!());

    let app = match app {
        Ok(app) => app,
        Err(e) => {
            // Falha ao iniciar a janela/runtime: não há como continuar.
            eprintln!("erro ao iniciar o Rumvex: {e}");
            std::process::exit(1);
        }
    };

    app.run(|handle, event| {
        // Não dá para contar com o Drop do estado gerenciado na saída: encerra explicitamente.
        if let RunEvent::Exit = event {
            handle.state::<SessionManager>().close_all();
            handle.state::<HistoryHub>().finish_all();
        }
    });
}

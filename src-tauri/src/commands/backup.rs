//! Backup da configuração de um equipamento: a tela junta a saída do comando (que já aparece no
//! terminal) e manda aqui só o texto. O nome e a pasta vêm do host salvo; a tela nunca escolhe
//! caminho.

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use rumvex_store::{Id, backup_content, backup_name};

use super::error::{CommandError, ErrorKind};
use super::hosts::write_new_file;
use crate::state::StoreState;

/// Pasta dos backups dentro de Documentos.
const BACKUP_DIR: [&str; 2] = ["Rumvex", "Backups"];

/// Backup gravado: só nomes (o caminho completo tem o usuário do Windows).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    /// Pasta do equipamento dentro de `Documentos\Rumvex\Backups`.
    pub folder: String,
    pub file_name: String,
    /// A pasta Documentos está dentro do OneDrive: o arquivo vai para a nuvem (aviso na tela).
    pub synced: bool,
}

/// O caminho está dentro de uma pasta do OneDrive (Documentos redirecionado, comum em PC de
/// empresa)? Comparação sem diferenciar maiúsculas, como no Windows.
fn is_synced(dir: &std::path::Path) -> bool {
    let dir = dir.to_string_lossy().to_lowercase();
    ["OneDrive", "OneDriveCommercial", "OneDriveConsumer"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|root| root.to_string_lossy().to_lowercase())
        .any(|root| !root.is_empty() && dir.starts_with(&root))
}

/// Grava a configuração do host `host_id` em `Documentos\Rumvex\Backups\<IP - DESCRIÇÃO>`, num
/// arquivo novo (nunca sobrescreve). `taken_at` = `2026-12-18_1530` (hora local da tela).
#[tauri::command]
pub async fn backup_save(
    host_id: Id,
    content: String,
    taken_at: String,
    app: AppHandle,
    store: State<'_, StoreState>,
) -> Result<BackupInfo, CommandError> {
    let documents = app
        .path()
        .document_dir()
        .map_err(|_| CommandError::new(ErrorKind::NotFound, "pasta Documentos não encontrada"))?;
    super::hosts::with_store(store, move |s| {
        let name = backup_name(&s.host(host_id)?, &taken_at)?;
        let content = backup_content(&content)?;
        let synced = is_synced(&documents);
        let mut dir = documents;
        for part in BACKUP_DIR {
            dir.push(part);
        }
        dir.push(&name.folder);
        std::fs::create_dir_all(&dir).map_err(|_| {
            CommandError::new(
                ErrorKind::Internal,
                "não foi possível criar a pasta de backups",
            )
        })?;
        let file_name = write_new_file(&dir, &name.stem, "txt", content.as_bytes())?;
        Ok(BackupInfo {
            folder: name.folder,
            file_name,
            synced,
        })
    })
    .await
}

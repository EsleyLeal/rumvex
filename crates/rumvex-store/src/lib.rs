//! Persistência do Rumvex (ADR-0003).
//!
//! - SQLite: pastas, hosts, credenciais (sem senha) e host keys conhecidas.
//! - Segredos (senhas) ficam **somente** no keyring do sistema, nunca no SQLite.
//!
//! Este crate não depende de `tauri`.

mod backup;
mod error;
mod history;
mod import;
mod model;
mod public_routers;
mod schema;
mod secret;
mod store;
mod transfer;

pub use backup::{BackupName, MAX_BACKUP_BYTES, backup_content, backup_name};
pub use error::{Result, StoreError};
pub use history::{
    History, HistoryLimits, HistoryPage, HistoryRecording, HistorySession, HistoryState,
};
pub use import::{ImportIssue, ImportReport, MAX_IMPORT_BYTES};
pub use model::{
    Credential, CredentialGroup, DescriptionSource, Folder, Host, HostKeyCheck, Id, KnownHost,
    NameOutcome, NewHost, OrderItem, Protocol, Shortcut,
};
pub use public_routers::{PublicRoutersReport, TROUBLESHOOTING_FOLDER};
pub use secret::{KeyringSecretStore, MemorySecretStore, SecretStore, SecretString};
pub use store::{Store, after_login_command, check_username, normalize_address};
pub use transfer::{CredentialImport, MAX_CREDENTIALS_FILE, MAX_SESSIONS_FILE, MIN_FILE_PASSWORD};

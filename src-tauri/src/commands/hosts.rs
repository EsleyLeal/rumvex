//! Comandos IPC da árvore de sessões salvas: pastas, hosts, credenciais e host keys
//! (ADR-0003). Só traduz IPC ⇄ `rumvex-store`; as regras (description manual nunca
//! sobrescrita, pasta só apaga vazia, host key nunca trocada em silêncio) ficam no store.
//!
//! Senha nunca sai daqui: credencial vai para a UI só com `hasPassword`.

use std::fs::OpenOptions;
use std::io::{ErrorKind as IoErrorKind, Write};
use std::path::Path;

use rumvex_store::{
    Credential, CredentialGroup, DescriptionSource, Folder, Host, Id, ImportReport,
    MAX_SESSIONS_FILE, OrderItem, Store, after_login_command,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use super::error::{CommandError, ErrorKind};
use super::history::HistoryHub;
use super::ssh::Password;
use crate::state::{StoreState, blocking};

/// Pasta da árvore.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderInfo {
    pub id: Id,
    pub name: String,
    pub parent_id: Option<Id>,
    /// Ordem entre as irmãs (arrastar); `null` = por nome, no fim.
    pub position: Option<i64>,
}

impl From<Folder> for FolderInfo {
    fn from(f: Folder) -> Self {
        Self {
            id: f.id,
            name: f.name,
            parent_id: f.parent_id,
            position: f.position,
        }
    }
}

/// Credencial **sem senha**: só se há senha salva.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialInfo {
    pub id: Id,
    pub name: String,
    pub username: String,
    pub has_password: bool,
    /// Há senha do `enable` salva.
    pub has_enable: bool,
    /// Liberada para ser digitada em sessão Telnet.
    pub telnet: bool,
    /// Comando digitado depois de entrar no Telnet (ex.: `show run`).
    pub after_login: Option<String>,
    /// Grupo (ex.: "OLT"); `null` = sem grupo.
    pub group_id: Option<Id>,
    /// Entra no SSH com a chave privada deste arquivo. Só o caminho; nunca o conteúdo.
    pub key_path: Option<String>,
}

/// Grupo de credenciais.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialGroupInfo {
    pub id: Id,
    pub name: String,
}

impl From<CredentialGroup> for CredentialGroupInfo {
    fn from(g: CredentialGroup) -> Self {
        Self {
            id: g.id,
            name: g.name,
        }
    }
}

impl CredentialInfo {
    /// Cofre com falha = "sem senha" (a UI pede login; não trava a árvore).
    pub fn from_store(store: &Store, c: Credential) -> Self {
        let has_password = store.credential_has_password(c.id).unwrap_or(false);
        let has_enable = store.credential_has_enable(c.id).unwrap_or(false);
        Self {
            id: c.id,
            name: c.name,
            username: c.username,
            has_password,
            has_enable,
            telnet: c.telnet,
            after_login: c.after_login,
            group_id: c.group_id,
            key_path: c.key_path,
        }
    }
}

/// Host salvo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostInfo {
    pub id: Id,
    pub address: String,
    pub port: u16,
    /// `ssh` ou `telnet`.
    pub protocol: &'static str,
    pub credential_id: Option<Id>,
    pub folder_id: Option<Id>,
    pub description: Option<String>,
    /// `manual`, `prompt` ou `null`.
    pub description_source: Option<&'static str>,
    /// Segundos desde 1970 (UTC).
    pub last_used_at: Option<i64>,
    pub legacy_algorithms: bool,
    /// Nome que este endereço tinha antes.
    pub previous_description: Option<String>,
    /// Ordem dentro da pasta (arrastar); `null` = por nome, no fim.
    pub position: Option<i64>,
}

impl From<Host> for HostInfo {
    fn from(h: Host) -> Self {
        Self {
            id: h.id,
            address: h.address,
            port: h.port,
            protocol: h.protocol.as_str(),
            credential_id: h.credential_id,
            folder_id: h.folder_id,
            description: h.description,
            description_source: h.description_source.map(DescriptionSource::as_str),
            last_used_at: h.last_used_at,
            legacy_algorithms: h.legacy_algorithms,
            previous_description: h.previous_description,
            position: h.position,
        }
    }
}

/// Tudo o que a árvore lateral mostra.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionsTree {
    pub folders: Vec<FolderInfo>,
    pub hosts: Vec<HostInfo>,
    pub credentials: Vec<CredentialInfo>,
    pub credential_groups: Vec<CredentialGroupInfo>,
    /// Hosts que também aparecem em outra pasta.
    pub shortcuts: Vec<ShortcutInfo>,
}

/// O host `host_id` também aparece na pasta `folder_id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutInfo {
    pub folder_id: Id,
    pub host_id: Id,
    pub position: Option<i64>,
}

pub(crate) fn tree(store: &Store) -> Result<SessionsTree, CommandError> {
    let credentials = store
        .credentials()?
        .into_iter()
        .map(|c| CredentialInfo::from_store(store, c))
        .collect();
    Ok(SessionsTree {
        folders: store.folders()?.into_iter().map(Into::into).collect(),
        hosts: store.hosts()?.into_iter().map(Into::into).collect(),
        credentials,
        credential_groups: store
            .credential_groups()?
            .into_iter()
            .map(Into::into)
            .collect(),
        shortcuts: store
            .shortcuts()?
            .into_iter()
            .map(|l| ShortcutInfo {
                folder_id: l.folder_id,
                host_id: l.host_id,
                position: l.position,
            })
            .collect(),
    })
}

/// Roda `work` com o store numa thread de bloqueio.
pub(crate) async fn with_store<T, F>(
    state: State<'_, StoreState>,
    work: F,
) -> Result<T, CommandError>
where
    T: Send + 'static,
    F: FnOnce(&Store) -> Result<T, CommandError> + Send + 'static,
{
    let store = state.get()?;
    blocking(move || work(&store)).await
}

#[tauri::command]
pub async fn sessions_tree(store: State<'_, StoreState>) -> Result<SessionsTree, CommandError> {
    with_store(store, tree).await
}

// ----------------------------------------------------------------- pastas

#[tauri::command]
pub async fn folder_create(
    name: String,
    parent_id: Option<Id>,
    store: State<'_, StoreState>,
) -> Result<FolderInfo, CommandError> {
    with_store(store, move |s| {
        Ok(s.create_folder(&name, parent_id)?.into())
    })
    .await
}

#[tauri::command]
pub async fn folder_rename(
    id: Id,
    name: String,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    with_store(store, move |s| Ok(s.rename_folder(id, &name)?)).await
}

/// Só apaga pasta vazia (erro `conflict` se tiver subpastas ou hosts).
#[tauri::command]
pub async fn folder_delete(id: Id, store: State<'_, StoreState>) -> Result<(), CommandError> {
    with_store(store, move |s| Ok(s.delete_folder(id)?)).await
}

// ------------------------------------------------------------------ hosts

/// Description digitada (`null` limpa). Passa a valer como manual: o nome detectado não a
/// sobrescreve mais.
#[tauri::command]
pub async fn host_set_description(
    id: Id,
    description: Option<String>,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    with_store(store, move |s| {
        Ok(s.set_description(id, description.as_deref())?)
    })
    .await
}

#[tauri::command]
pub async fn host_move(
    id: Id,
    folder_id: Option<Id>,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    with_store(store, move |s| Ok(s.move_host(id, folder_id)?)).await
}

#[tauri::command]
pub async fn host_set_credential(
    id: Id,
    credential_id: Option<Id>,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    with_store(
        store,
        move |s| Ok(s.set_host_credential(id, credential_id)?),
    )
    .await
}

/// Liga/desliga "algoritmos legados" (SHA-1, CBC, 3DES) para o host.
#[tauri::command]
pub async fn host_set_legacy_algorithms(
    id: Id,
    enabled: bool,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    with_store(store, move |s| {
        Ok(s.set_host_legacy_algorithms(id, enabled)?)
    })
    .await
}

/// Faz o host aparecer também na pasta (atalho).
#[tauri::command]
pub async fn host_shortcut_add(
    folder_id: Id,
    host_id: Id,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    with_store(store, move |s| Ok(s.add_shortcut(folder_id, host_id)?)).await
}

/// Item da árvore numa ordem nova.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "lowercase")]
pub enum OrderItemInput {
    Folder(Id),
    Host(Id),
    Shortcut(Id),
}

/// Grava a ordem arrastada dos itens de uma pasta (`parent_id` nulo = raiz).
#[tauri::command]
pub async fn tree_reorder(
    parent_id: Option<Id>,
    items: Vec<OrderItemInput>,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    let items: Vec<OrderItem> = items
        .into_iter()
        .map(|i| match i {
            OrderItemInput::Folder(id) => OrderItem::Folder(id),
            OrderItemInput::Host(id) => OrderItem::Host(id),
            OrderItemInput::Shortcut(id) => OrderItem::Shortcut(id),
        })
        .collect();
    with_store(store, move |s| Ok(s.reorder(parent_id, &items)?)).await
}

/// Tira o atalho; o host continua na pasta dele.
#[tauri::command]
pub async fn host_shortcut_remove(
    folder_id: Id,
    host_id: Id,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    with_store(store, move |s| Ok(s.remove_shortcut(folder_id, host_id)?)).await
}

/// Resultado de "Adicionar roteadores públicos".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicRoutersInfo {
    pub folder_id: Id,
    pub created: usize,
    pub existing: usize,
    pub shortcuts: usize,
}

/// Cria (ou completa) a pasta TROUBLESHOOTING DESTINO com os roteadores públicos embutidos no
/// app. O front não escolhe endereço nenhum.
#[tauri::command]
pub async fn public_routers_add(
    store: State<'_, StoreState>,
) -> Result<PublicRoutersInfo, CommandError> {
    with_store(store, move |s| {
        let r = s.add_public_routers()?;
        Ok(PublicRoutersInfo {
            folder_id: r.folder_id,
            created: r.created,
            existing: r.existing,
            shortcuts: r.shortcuts,
        })
    })
    .await
}

/// Apaga o host e o histórico de sessão dele. A credencial (compartilhada) e a host key continuam.
#[tauri::command]
pub async fn host_delete(
    id: Id,
    store: State<'_, StoreState>,
    history: State<'_, HistoryHub>,
) -> Result<(), CommandError> {
    with_store(store, move |s| Ok(s.delete_host(id)?)).await?;
    history.forget(id);
    history.sweep();
    Ok(())
}

// ------------------------------------------------------------ credenciais

#[tauri::command]
pub async fn credential_update(
    id: Id,
    name: String,
    username: String,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    with_store(store, move |s| {
        Ok(s.update_credential(id, &name, &username)?)
    })
    .await
}

/// Apaga a senha salva (os hosts da credencial voltam a pedir login).
#[tauri::command]
pub async fn credential_forget_password(
    id: Id,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    with_store(store, move |s| {
        s.credential(id)?; // id inexistente = notFound, não "ok"
        Ok(s.forget_credential_password(id)?)
    })
    .await
}

/// Login novo, criado pela tela (sem conectar). As senhas vão direto para o cofre.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewCredential {
    pub name: String,
    pub username: String,
    pub password: Option<Password>,
    /// Senha do `enable` (Cisco e parecidos).
    pub enable: Option<Password>,
    /// Comando digitado depois de entrar (ex.: `show run`).
    #[serde(default)]
    pub after_login: Option<String>,
    /// Grupo do login (ex.: "OLT").
    #[serde(default)]
    pub group_id: Option<Id>,
}

fn create_credential(s: &Store, request: NewCredential) -> Result<CredentialInfo, CommandError> {
    let NewCredential {
        name,
        username,
        password,
        enable,
        after_login,
        group_id,
    } = request;
    // Valida antes de criar: comando inválido não deixa login pela metade.
    let after_login = after_login
        .as_deref()
        .map(after_login_command)
        .transpose()?
        .flatten();
    // Uma transação só: grupo e comando já certos, nada fica pela metade.
    let created = s.create_grouped_login(
        &name,
        &username,
        password.as_ref().map(Password::expose),
        enable.as_ref().map(Password::expose),
        after_login.as_deref(),
        group_id,
    )?;
    Ok(CredentialInfo::from_store(s, created))
}

#[tauri::command]
pub async fn credential_create(
    request: NewCredential,
    store: State<'_, StoreState>,
) -> Result<CredentialInfo, CommandError> {
    with_store(store, move |s| create_credential(s, request)).await
}

// ------------------------------------------------- grupos de credenciais

#[tauri::command]
pub async fn credential_group_create(
    name: String,
    store: State<'_, StoreState>,
) -> Result<CredentialGroupInfo, CommandError> {
    with_store(store, move |s| Ok(s.create_credential_group(&name)?.into())).await
}

#[tauri::command]
pub async fn credential_group_rename(
    id: Id,
    name: String,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    with_store(store, move |s| Ok(s.rename_credential_group(id, &name)?)).await
}

/// Apaga o grupo; os logins dele ficam sem grupo.
#[tauri::command]
pub async fn credential_group_delete(
    id: Id,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    with_store(store, move |s| Ok(s.delete_credential_group(id)?)).await
}

/// Põe o login num grupo (`null` = sem grupo).
#[tauri::command]
pub async fn credential_set_group(
    id: Id,
    group_id: Option<Id>,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    with_store(store, move |s| Ok(s.set_credential_group(id, group_id)?)).await
}

/// Copia o login (mesmo usuário e senhas) com outro nome, grupo e comando. As senhas são
/// copiadas no backend, de uma entrada do cofre para outra: nunca chegam à tela.
#[tauri::command]
pub async fn credential_duplicate(
    id: Id,
    name: String,
    group_id: Option<Id>,
    after_login: Option<String>,
    store: State<'_, StoreState>,
) -> Result<CredentialInfo, CommandError> {
    with_store(store, move |s| {
        let created = s.duplicate_credential(id, &name, group_id, after_login.as_deref())?;
        Ok(CredentialInfo::from_store(s, created))
    })
    .await
}

/// Qual senha da credencial.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SecretKind {
    Password,
    Enable,
}

/// Define ou troca a senha de login ou a do `enable`. Vale para todos os hosts da credencial.
#[tauri::command]
pub async fn credential_set_secret(
    id: Id,
    kind: SecretKind,
    value: Password,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    with_store(store, move |s| {
        match kind {
            SecretKind::Password => s.set_credential_password(id, value.expose())?,
            SecretKind::Enable => s.set_credential_enable(id, value.expose())?,
        }
        Ok(())
    })
    .await
}

/// Libera (ou não) a credencial para ser digitada em sessão Telnet, em texto puro.
#[tauri::command]
pub async fn credential_set_telnet(
    id: Id,
    enabled: bool,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    with_store(store, move |s| Ok(s.set_credential_telnet(id, enabled)?)).await
}

/// Comando digitado depois de entrar no Telnet (ex.: `show run`). Vazio ou `None` apaga.
#[tauri::command]
pub async fn credential_set_after_login(
    id: Id,
    command: Option<String>,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    with_store(store, move |s| {
        Ok(s.set_credential_after_login(id, command.as_deref())?)
    })
    .await
}

/// Apaga a credencial e as senhas dela no cofre. Os hosts que a usavam ficam sem login.
#[tauri::command]
pub async fn credential_delete(id: Id, store: State<'_, StoreState>) -> Result<(), CommandError> {
    with_store(store, move |s| Ok(s.delete_credential(id)?)).await
}

/// Apaga a senha do `enable` salva.
#[tauri::command]
pub async fn credential_forget_enable(
    id: Id,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    with_store(store, move |s| {
        s.credential(id)?;
        Ok(s.forget_credential_enable(id)?)
    })
    .await
}

// -------------------------------------------------------------- host keys

/// Esquece a host key de um endereço/porta (ação explícita, ex.: equipamento trocado). A
/// próxima conexão pergunta de novo, mostrando a nova impressão digital.
#[tauri::command]
pub async fn host_key_forget(
    address: String,
    port: u16,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    if port == 0 {
        return Err(CommandError::invalid("porta"));
    }
    with_store(store, move |s| Ok(s.forget_host_key(&address, port)?)).await
}

// ------------------------------------------------------------- importação

/// Linha do CSV que não entra, com o motivo (texto fixo, sem o conteúdo da linha).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportIssueInfo {
    pub line: usize,
    pub reason: &'static str,
}

/// Resultado (ou prévia) da importação de hosts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportInfo {
    pub created: usize,
    /// Quantos dos novos são Telnet.
    pub telnet: usize,
    pub existing: usize,
    pub folders_created: usize,
    /// Atalhos novos.
    pub shortcuts: usize,
    pub issues: Vec<ImportIssueInfo>,
}

impl From<ImportReport> for ImportInfo {
    fn from(r: ImportReport) -> Self {
        Self {
            created: r.created,
            telnet: r.telnet,
            existing: r.existing,
            folders_created: r.folders_created,
            shortcuts: r.shortcuts,
            issues: r
                .issues
                .into_iter()
                .map(|i| ImportIssueInfo {
                    line: i.line,
                    reason: i.reason,
                })
                .collect(),
        }
    }
}

/// Mostra o que o CSV mudaria, sem gravar. Recebe o **conteúdo** do arquivo escolhido pelo
/// usuário, nunca um caminho: o front não ganha leitura de disco.
#[tauri::command]
pub async fn hosts_import_preview(
    csv: String,
    store: State<'_, StoreState>,
) -> Result<ImportInfo, CommandError> {
    with_store(store, move |s| Ok(s.preview_import(&csv)?.into())).await
}

/// Importa os hosts do CSV (o backend valida tudo de novo). Host já salvo não muda.
#[tauri::command]
pub async fn hosts_import(
    csv: String,
    store: State<'_, StoreState>,
) -> Result<ImportInfo, CommandError> {
    with_store(store, move |s| Ok(s.import_hosts(&csv)?.into())).await
}

// ------------------------------------------------------------- exportação

/// Arquivo gerado na pasta Downloads do usuário.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportInfo {
    /// Só o nome do arquivo (o caminho tem o usuário do Windows).
    pub file_name: String,
    pub hosts: usize,
}

const EXPORT_NAME: &str = "rumvex-sessoes";
/// Arquivo de sessões cifrado com a senha do arquivo.
const EXPORT_EXT: &str = "npsess";
const CREDENTIALS_NAME: &str = "rumvex-credenciais";
const CREDENTIALS_EXT: &str = "npcred";
const MAX_EXPORT_FILES: u32 = 1000;

/// Grava num arquivo **novo** em `dir` (`stem.ext`, `stem (2).ext`…): nunca sobrescreve.
pub(crate) fn write_new_file(
    dir: &Path,
    stem: &str,
    ext: &str,
    content: &[u8],
) -> Result<String, CommandError> {
    let failed = || CommandError::new(ErrorKind::Internal, "não foi possível gravar o arquivo");
    for n in 1..=MAX_EXPORT_FILES {
        let name = match n {
            1 => format!("{stem}.{ext}"),
            n => format!("{stem} ({n}).{ext}"),
        };
        let path = dir.join(&name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                return match file.write_all(content) {
                    Ok(()) => Ok(name),
                    Err(_) => {
                        // Arquivo pela metade (ex.: disco cheio): não deixar para trás.
                        drop(file);
                        let _ = std::fs::remove_file(&path);
                        Err(failed())
                    }
                };
            }
            Err(e) if e.kind() == IoErrorKind::AlreadyExists => {}
            Err(_) => return Err(failed()),
        }
    }
    Err(failed())
}

/// Exporta todos os hosts (sem usuário, senha ou host key) para a pasta Downloads, num arquivo
/// `.npsess` **cifrado** com a senha do arquivo (Argon2id + AES-256-GCM): o inventário da rede
/// nunca sai em texto aberto. O front não escolhe caminho nem conteúdo.
#[tauri::command]
pub async fn hosts_export(
    file_password: Password,
    app: AppHandle,
    store: State<'_, StoreState>,
) -> Result<ExportInfo, CommandError> {
    let dir = app
        .path()
        .download_dir()
        .map_err(|_| CommandError::new(ErrorKind::NotFound, "pasta Downloads não encontrada"))?;
    with_store(store, move |s| {
        let (data, hosts) = s.export_hosts_sealed(file_password.expose())?;
        Ok(ExportInfo {
            file_name: write_new_file(&dir, EXPORT_NAME, EXPORT_EXT, &data)?,
            hosts,
        })
    })
    .await
}

/// Abre um arquivo de sessões (`.npsess`) e devolve o CSV de dentro, que segue para
/// `hosts_import_preview` e `hosts_import`. Recebe o **conteúdo** escolhido pelo usuário, nunca
/// um caminho. O CSV não tem segredos (só pastas, nomes, IPs e portas).
#[tauri::command]
pub async fn hosts_file_open(
    data: Vec<u8>,
    file_password: Password,
) -> Result<String, CommandError> {
    if data.len() > MAX_SESSIONS_FILE {
        return Err(CommandError::new(
            ErrorKind::TooLarge,
            "arquivo grande demais (máximo 1 MB)",
        ));
    }
    // Argon2id leva um tempo: fora da thread do IPC.
    blocking(move || Ok(Store::open_hosts_file(&data, file_password.expose())?)).await
}

// ------------------------------------------------- credenciais entre PCs

/// Arquivo de credenciais gerado na pasta Downloads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialsExportInfo {
    /// Só o nome do arquivo (o caminho tem o usuário do Windows).
    pub file_name: String,
    pub credentials: usize,
}

/// Exporta as credenciais escolhidas, **com as senhas**, num arquivo cifrado com a senha do
/// arquivo (Argon2id + AES-256-GCM). O front escolhe só os ids e a senha do arquivo.
#[tauri::command]
pub async fn credentials_export(
    ids: Vec<Id>,
    file_password: Password,
    app: AppHandle,
    store: State<'_, StoreState>,
) -> Result<CredentialsExportInfo, CommandError> {
    let dir = app
        .path()
        .download_dir()
        .map_err(|_| CommandError::new(ErrorKind::NotFound, "pasta Downloads não encontrada"))?;
    with_store(store, move |s| {
        let data = s.export_credentials(&ids, file_password.expose())?;
        Ok(CredentialsExportInfo {
            file_name: write_new_file(&dir, CREDENTIALS_NAME, CREDENTIALS_EXT, &data)?,
            credentials: ids.len(),
        })
    })
    .await
}

/// Resultado da importação: só nomes, nunca senha.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialsImportInfo {
    pub created: Vec<String>,
    pub existing: Vec<String>,
    pub invalid: Vec<String>,
}

/// Importa o arquivo de credenciais. Recebe o **conteúdo** escolhido pelo usuário, nunca um
/// caminho. Credencial com nome que já existe aqui fica como está.
#[tauri::command]
pub async fn credentials_import(
    data: Vec<u8>,
    file_password: Password,
    store: State<'_, StoreState>,
) -> Result<CredentialsImportInfo, CommandError> {
    with_store(store, move |s| {
        let r = s.import_credentials(&data, file_password.expose())?;
        Ok(CredentialsImportInfo {
            created: r.created,
            existing: r.existing,
            invalid: r.invalid,
        })
    })
    .await
}

// ---------------------------------------------------------- identificação

/// Resposta ao evento `nameDiffers`: trocar o nome salvo pelo do prompt, ou manter.
#[tauri::command]
pub async fn host_resolve_name(
    id: Id,
    name: String,
    accept: bool,
    store: State<'_, StoreState>,
) -> Result<(), CommandError> {
    with_store(store, move |s| {
        Ok(s.resolve_detected_name(id, &name, accept)?)
    })
    .await
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use rumvex_store::{MemorySecretStore, Protocol};

    fn store() -> Store {
        Store::open_in_memory(Box::new(MemorySecretStore::new())).unwrap()
    }

    #[test]
    fn ordem_chega_da_ui_com_o_tipo_de_cada_item() {
        let itens: Vec<OrderItemInput> = serde_json::from_str(
            r#"[{"kind":"folder","id":1},{"kind":"host","id":2},{"kind":"shortcut","id":3}]"#,
        )
        .unwrap();
        assert!(matches!(
            itens[..],
            [
                OrderItemInput::Folder(1),
                OrderItemInput::Host(2),
                OrderItemInput::Shortcut(3)
            ]
        ));
        assert!(serde_json::from_str::<Vec<OrderItemInput>>(r#"[{"kind":"x","id":1}]"#).is_err());
    }

    #[test]
    fn importacao_vai_para_a_ui_em_camel_case() {
        let csv = "endereco;protocolo;pasta\n192.0.2.1;telnet;AA/UM\n192.0.2.2;rdp;\n";
        let info: ImportInfo = store().preview_import(csv).unwrap().into();
        assert_eq!(
            serde_json::to_string(&info).unwrap(),
            r#"{"created":1,"telnet":1,"existing":0,"foldersCreated":2,"shortcuts":0,"issues":[{"line":3,"reason":"protocolo inválido (use ssh ou telnet)"}]}"#
        );
    }

    #[test]
    fn exportacao_nunca_sobrescreve() {
        let dir = std::env::temp_dir().join(format!("rumvex-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let grava = |dir: &Path, conteudo: &str| {
            write_new_file(dir, EXPORT_NAME, EXPORT_EXT, conteudo.as_bytes())
        };
        assert_eq!(grava(&dir, "um").unwrap(), "rumvex-sessoes.npsess");
        assert_eq!(grava(&dir, "dois").unwrap(), "rumvex-sessoes (2).npsess");
        let primeiro = std::fs::read_to_string(dir.join("rumvex-sessoes.npsess")).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(primeiro, "um");
        let erro = grava(&dir, "x").unwrap_err();
        assert!(!erro.message.contains("rumvex-export"), "sem caminho");
    }

    #[test]
    fn credenciais_vao_para_um_arquivo_novo_e_voltam_so_com_nomes() {
        let dir = std::env::temp_dir().join(format!("np-cred-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let s = store();
        let c = s.create_login("Cisco", "c", Some("l0gin"), None).unwrap();
        let data = s.export_credentials(&[c.id], "senha-do-arquivo").unwrap();
        let nome = write_new_file(&dir, CREDENTIALS_NAME, CREDENTIALS_EXT, &data).unwrap();
        assert_eq!(nome, "rumvex-credenciais.npcred");
        let de_novo = write_new_file(&dir, CREDENTIALS_NAME, CREDENTIALS_EXT, &data).unwrap();
        assert_eq!(de_novo, "rumvex-credenciais (2).npcred");
        let lido = std::fs::read(dir.join(&nome)).unwrap();
        let r = store()
            .import_credentials(&lido, "senha-do-arquivo")
            .unwrap();
        let info = serde_json::to_string(&CredentialsImportInfo {
            created: r.created,
            existing: r.existing,
            invalid: r.invalid,
        })
        .unwrap();
        assert_eq!(info, r#"{"created":["Cisco"],"existing":[],"invalid":[]}"#);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn login_novo_guarda_as_senhas_no_cofre_e_nunca_as_devolve() {
        let s = store();
        let json =
            r#"{"name":"Cliente Cisco","username":"cliente","password":"l0gin","enable":"en4ble"}"#;
        let pedido: NewCredential = serde_json::from_str(json).unwrap();
        assert!(!format!("{pedido:?}").contains("l0gin"));
        let info = create_credential(&s, pedido).unwrap();
        assert!(info.has_password && info.has_enable && info.telnet);
        let saida = serde_json::to_string(&tree(&s).unwrap()).unwrap();
        assert!(
            !saida.contains("l0gin") && !saida.contains("en4ble"),
            "{saida}"
        );
        assert!(saida.contains(r#""hasEnable":true"#));

        let sem_enable = r#"{"name":"MikroTik","username":"admin","password":null,"enable":null}"#;
        let info = create_credential(&s, serde_json::from_str(sem_enable).unwrap()).unwrap();
        assert!(!info.has_password && !info.has_enable);
        // Enable inválido: o login não fica pela metade.
        let com_comando = r#"{"name":"Cisco","username":"c","password":null,"enable":null,"afterLogin":"show run"}"#;
        let info = create_credential(&s, serde_json::from_str(com_comando).unwrap()).unwrap();
        assert_eq!(info.after_login.as_deref(), Some("show run"));
        let comando_ruim =
            r#"{"name":"Z","username":"z","password":null,"enable":null,"afterLogin":"a\rb"}"#;
        assert!(create_credential(&s, serde_json::from_str(comando_ruim).unwrap()).is_err());
        let ruim = r#"{"name":"X","username":"x","password":"a","enable":""}"#;
        assert!(create_credential(&s, serde_json::from_str(ruim).unwrap()).is_err());
        assert_eq!(s.credentials().unwrap().len(), 3);
        let com_grupo = r#"{"name":"Y","username":"y","password":null,"enable":null,"groupId":3}"#;
        let pedido: NewCredential = serde_json::from_str(com_grupo).unwrap();
        assert_eq!(pedido.group_id, Some(3));
        let extra = r#"{"name":"Y","username":"y","password":null,"enable":null,"host":1}"#;
        assert!(serde_json::from_str::<NewCredential>(extra).is_err());
    }

    #[test]
    fn arvore_mostra_tudo_sem_senha() {
        let s = store();
        let pasta = s.create_folder("POP A", None).unwrap();
        let h = s.ensure_host("198.51.100.101", 22, Protocol::Ssh).unwrap();
        s.move_host(h.id, Some(pasta.id)).unwrap();
        s.remember_login(h.id, "noc", "s3nha-secreta", true)
            .unwrap();
        s.apply_detected_description(h.id, "RTR-LAB-01").unwrap();

        let t = tree(&s).unwrap();
        assert_eq!(t.folders.len(), 1);
        assert_eq!(t.hosts[0].folder_id, Some(pasta.id));
        assert_eq!(t.hosts[0].protocol, "ssh");
        assert_eq!(t.hosts[0].description_source, Some("prompt"));
        assert!(t.credentials[0].has_password);

        let json = serde_json::to_string(&t).unwrap();
        assert!(!json.contains("s3nha"), "{json}");
        assert!(json.contains(r#""hasPassword":true"#));
        assert!(json.contains(r#""descriptionSource":"prompt""#));
        let olt = s.create_credential_group("OLT").unwrap();
        s.set_credential_group(t.credentials[0].id, Some(olt.id))
            .unwrap();
        let json = serde_json::to_string(&tree(&s).unwrap()).unwrap();
        assert!(
            json.contains(&format!(
                r#""credentialGroups":[{{"id":{},"name":"OLT"}}]"#,
                olt.id
            )),
            "{json}"
        );
        assert!(json.contains(&format!(r#""groupId":{}"#, olt.id)), "{json}");
        let copia = s
            .duplicate_credential(t.credentials[0].id, "Copia", Some(olt.id), None)
            .unwrap();
        let info = CredentialInfo::from_store(&s, copia);
        assert!(info.has_password, "a senha foi junto");
        assert!(!serde_json::to_string(&info).unwrap().contains("s3nha"));
        let atalho = s.create_folder("TS", None).unwrap();
        s.add_shortcut(atalho.id, h.id).unwrap();
        let json = serde_json::to_string(&tree(&s).unwrap()).unwrap();
        assert!(
            json.contains(&format!(
                r#""shortcuts":[{{"folderId":{},"hostId":{},"position":null}}]"#,
                atalho.id, h.id
            )),
            "{json}"
        );
    }
}

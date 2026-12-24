//! [`Store`]: SQLite (pastas, hosts, credenciais, host keys) + cofre de segredos.
//!
//! Regras (ADR-0003):
//! - senha só no [`SecretStore`], por credencial (`credential:<id>`);
//! - description detectada (`Prompt`) nunca sobrescreve uma `Manual`;
//! - host key registrada nunca é trocada em silêncio: chave diferente = [`HostKeyCheck::Changed`].

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::error::{Result, StoreError};
use crate::model::{
    Credential, CredentialGroup, DescriptionSource, Folder, Host, HostKeyCheck, Id, KnownHost,
    NameOutcome, NewHost, OrderItem, Protocol, Shortcut,
};
use crate::schema;
use crate::secret::{SecretStore, SecretString};
use rusqlite::{Connection, OptionalExtension, Row, params};

const MAX_ADDRESS: usize = 253;
const MAX_DETECTED: usize = 64;
pub(crate) const MAX_NAME: usize = 64;
const MAX_USERNAME: usize = 128;
/// Tamanho máximo do caminho do arquivo da chave privada.
const MAX_KEY_PATH: usize = 1024;
pub(crate) const MAX_DESCRIPTION: usize = 128;
const MAX_PASSWORD: usize = 1024;
const MAX_KEY_FIELD: usize = 256;

const HOST_COLUMNS: &str = "id, address, port, protocol, credential_id, folder_id, description, \
     description_source, last_used_at, created_at, legacy_algorithms, previous_description, position";
/// Tentativas de nome livre (`usuario`, `usuario (2)`…) ao criar a credencial de um login.
const MAX_NAME_ATTEMPTS: u32 = 100;
/// Grupo de um login novo.
#[derive(Debug, Clone, Copy)]
pub(crate) enum LoginGroup<'a> {
    None,
    Id(Id),
    /// Pelo nome, criando se não existe (importação).
    Named(&'a str),
}

/// Nome que a tela usa para os logins sem grupo: reservado, para não aparecer duas vezes.
const NO_GROUP_NAME: &str = "Sem grupo";

pub(crate) fn group_name(name: &str) -> Result<String> {
    let name = text(name, MAX_NAME, "nome do grupo")?;
    if name.to_lowercase() == NO_GROUP_NAME.to_lowercase() {
        return Err(StoreError::Invalid("nome do grupo (reservado)"));
    }
    Ok(name)
}

/// Id do grupo com esse nome (sem diferenciar maiúsculas), criando se não existe.
fn group_id_named(conn: &Connection, name: &str) -> Result<Id> {
    let existing = conn
        .query_row(
            "SELECT id FROM credential_groups WHERE name = ?1",
            [name],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM credential_groups", [], |row| {
        row.get(0)
    })?;
    if count >= MAX_CREDENTIAL_GROUPS {
        return Err(StoreError::Conflict("grupos de credenciais demais"));
    }
    conn.execute(
        "INSERT INTO credential_groups (name, created_at) VALUES (?1, ?2)",
        params![name, now()],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Grupos de credenciais (organização; um teto contra arquivo de importação abusivo).
pub(crate) const MAX_CREDENTIAL_GROUPS: i64 = 500;
/// Itens numa mesma pasta ao reordenar.
const MAX_ORDER_ITEMS: usize = 5000;

/// Persistência do Rumvex. Seguro para usar de várias threads (`Sync`).
pub struct Store {
    conn: Mutex<Connection>,
    pub(crate) secrets: Box<dyn SecretStore>,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store").finish_non_exhaustive()
    }
}

impl Store {
    /// Abre (ou cria) o banco no arquivo e aplica as migrações.
    pub fn open(path: impl AsRef<Path>, secrets: Box<dyn SecretStore>) -> Result<Self> {
        let conn = Connection::open(path)?;
        // WAL: leitura não bloqueia escrita. O pragma devolve o modo aplicado.
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get::<_, String>(0))?;
        Self::init(conn, secrets)
    }

    /// Banco em memória (testes).
    pub fn open_in_memory(secrets: Box<dyn SecretStore>) -> Result<Self> {
        Self::init(Connection::open_in_memory()?, secrets)
    }

    fn init(mut conn: Connection, secrets: Box<dyn SecretStore>) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        schema::migrate(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            secrets,
        })
    }

    pub(crate) fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // ---------------------------------------------------------------- pastas

    pub fn create_folder(&self, name: &str, parent_id: Option<Id>) -> Result<Folder> {
        let name = text(name, MAX_NAME, "nome da pasta")?;
        let conn = self.conn();
        conn.execute(
            "INSERT INTO folders (name, parent_id, created_at) VALUES (?1, ?2, ?3)",
            params![name, parent_id, now()],
        )
        .map_err(|e| constraint(e, "pasta já existe", "pasta pai não existe"))?;
        Ok(Folder {
            id: conn.last_insert_rowid(),
            name,
            parent_id,
            position: None,
        })
    }

    pub fn folders(&self) -> Result<Vec<Folder>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare("SELECT id, name, parent_id, position FROM folders ORDER BY name")?;
        let rows = stmt.query_map([], |row| {
            Ok(Folder {
                id: row.get(0)?,
                name: row.get(1)?,
                parent_id: row.get(2)?,
                position: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn rename_folder(&self, id: Id, name: &str) -> Result<()> {
        let name = text(name, MAX_NAME, "nome da pasta")?;
        let changed = self.conn().execute(
            "UPDATE folders SET name = ?1 WHERE id = ?2",
            params![name, id],
        )?;
        found(changed)
    }

    /// Só apaga pasta vazia (sem subpastas nem hosts).
    pub fn delete_folder(&self, id: Id) -> Result<()> {
        let changed = self
            .conn()
            .execute("DELETE FROM folders WHERE id = ?1", [id])
            .map_err(|e| constraint(e, "pasta já existe", "a pasta não está vazia"))?;
        found(changed)
    }

    // ----------------------------------------------------------- credenciais

    /// Cria a credencial; com `password`, salva a senha no cofre. Se o cofre falhar, nada fica salvo.
    pub fn create_credential(
        &self,
        name: &str,
        username: &str,
        password: Option<&str>,
    ) -> Result<Credential> {
        let name = text(name, MAX_NAME, "nome da credencial")?;
        let username = text(username, MAX_USERNAME, "usuário")?;
        if let Some(password) = password {
            check_password(password)?;
        }
        let mut conn = self.conn();
        // Transação: se o cofre falhar, o `tx` é descartado sem commit (rollback).
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO credentials (name, username, created_at) VALUES (?1, ?2, ?3)",
            params![name, username, now()],
        )
        .map_err(|e| {
            constraint(
                e,
                "já existe uma credencial com esse nome",
                "credencial inválida",
            )
        })?;
        let id = tx.last_insert_rowid();
        if let Some(password) = password {
            self.secrets
                .set(&credential_secret_key(&tx, id)?, password)?;
        }
        tx.commit()?;
        Ok(Credential {
            id,
            name,
            username,
            telnet: false,
            after_login: None,
            group_id: None,
            key_path: None,
        })
    }

    /// Login com nome criado pela tela (ex.: "Cliente Cisco"): já liberado para o Telnet. Tudo ou
    /// nada: se o cofre falhar em qualquer senha, nada fica salvo.
    pub fn create_login(
        &self,
        name: &str,
        username: &str,
        password: Option<&str>,
        enable: Option<&str>,
    ) -> Result<Credential> {
        self.create_login_with(
            name,
            username,
            password,
            enable,
            true,
            None,
            LoginGroup::None,
        )
    }

    /// Login criado pela tela já no grupo e com o comando de depois: tudo numa transação.
    pub fn create_grouped_login(
        &self,
        name: &str,
        username: &str,
        password: Option<&str>,
        enable: Option<&str>,
        after_login: Option<&str>,
        group_id: Option<Id>,
    ) -> Result<Credential> {
        let group = group_id.map_or(LoginGroup::None, LoginGroup::Id);
        self.create_login_with(name, username, password, enable, true, after_login, group)
    }

    /// Como [`Store::create_login`], já com a liberação para o Telnet e o comando de depois
    /// (importação): tudo numa transação, nada fica pela metade.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn create_login_with(
        &self,
        name: &str,
        username: &str,
        password: Option<&str>,
        enable: Option<&str>,
        telnet: bool,
        after_login: Option<&str>,
        group: LoginGroup<'_>,
    ) -> Result<Credential> {
        let after_login = after_login.map(after_login_command).transpose()?.flatten();
        let name = text(name, MAX_NAME, "nome da credencial")?;
        let username = text(username, MAX_USERNAME, "usuário")?;
        if let Some(password) = password {
            check_password(password)?;
        }
        if let Some(enable) = enable {
            check_typed_secret(enable)?;
        }
        let group_name = match group {
            LoginGroup::Named(group) => Some(group_name(group)?),
            _ => None,
        };
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        // Grupo pelo nome (importação) resolvido na mesma transação: login recusado não deixa grupo.
        let group_id = match (group, group_name) {
            (LoginGroup::Id(id), _) => Some(id),
            (_, Some(group)) => Some(group_id_named(&tx, &group)?),
            _ => None,
        };
        tx.execute(
            "INSERT INTO credentials (name, username, telnet, after_login, group_id, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![name, username, telnet, after_login, group_id, now()],
        )
        .map_err(|e| {
            constraint(
                e,
                "já existe uma credencial com esse nome",
                "grupo de credenciais não existe",
            )
        })?;
        let id = tx.last_insert_rowid();
        let key = credential_secret_key(&tx, id)?;
        let enable_key = format!("{key}:enable");
        // Qualquer falha depois de gravar no cofre apaga o que foi gravado: nada fica órfão.
        let saved = (|| {
            if let Some(password) = password {
                self.secrets.set(&key, password)?;
            }
            if let Some(enable) = enable {
                self.secrets.set(&enable_key, enable)?;
            }
            tx.commit()?;
            Ok(())
        })();
        if let Err(e) = saved {
            let _ = self.secrets.delete(&enable_key);
            let _ = self.secrets.delete(&key);
            return Err(e);
        }
        Ok(Credential {
            id,
            name,
            username,
            telnet,
            after_login,
            group_id,
            key_path: None,
        })
    }

    /// Cópia do login (mesmo usuário e senhas) com outro nome, grupo e comando de depois. As
    /// senhas vão de uma entrada do cofre para a outra aqui dentro: nunca passam pela tela.
    pub fn duplicate_credential(
        &self,
        id: Id,
        name: &str,
        group_id: Option<Id>,
        after_login: Option<&str>,
    ) -> Result<Credential> {
        let source = self.credential(id)?;
        let password = self.credential_password(id)?;
        let enable = self.credential_enable(id)?;
        let mut copy = self.create_login_with(
            name,
            &source.username,
            password.as_ref().map(SecretString::expose),
            enable.as_ref().map(SecretString::expose),
            source.telnet,
            after_login,
            group_id.map_or(LoginGroup::None, LoginGroup::Id),
        )?;
        if let Some(path) = source.key_path {
            let keyed = self.credential_key_passphrase(id).and_then(|p| {
                self.set_credential_key(copy.id, &path, p.as_ref().map(SecretString::expose))
            });
            if let Err(e) = keyed {
                // Tudo ou nada: sem a chave, a cópia seria um login vazio.
                let _ = self.delete_credential(copy.id);
                return Err(e);
            }
            copy.key_path = Some(path);
        }
        Ok(copy)
    }

    /// Passa a entrar no SSH com a chave deste arquivo. `passphrase` = senha da chave a guardar no
    /// cofre; `None` mantém a que estiver salva.
    fn set_credential_key(&self, id: Id, path: &str, passphrase: Option<&str>) -> Result<()> {
        let path = text(path, MAX_KEY_PATH, "arquivo da chave")?;
        if let Some(passphrase) = passphrase {
            check_password(passphrase)?;
            let key = passphrase_secret_key(&self.conn(), id)?;
            self.secrets.set(&key, passphrase)?;
        }
        let changed = self.conn().execute(
            "UPDATE credentials SET key_path = ?1 WHERE id = ?2",
            params![path, id],
        )?;
        found(changed)
    }

    /// Senha da chave privada, para o backend abrir o arquivo. **Nunca** devolver para a UI, nem
    /// usar como senha de login: fica em outra entrada do cofre.
    pub fn credential_key_passphrase(&self, id: Id) -> Result<Option<SecretString>> {
        let key = passphrase_secret_key(&self.conn(), id)?;
        self.secrets.get(&key)
    }

    /// Põe o login num grupo (`None` = sem grupo).
    pub fn set_credential_group(&self, id: Id, group_id: Option<Id>) -> Result<()> {
        let changed = self
            .conn()
            .execute(
                "UPDATE credentials SET group_id = ?1 WHERE id = ?2",
                params![group_id, id],
            )
            .map_err(|e| constraint(e, "credencial inválida", "grupo de credenciais não existe"))?;
        found(changed)
    }

    // ------------------------------------------------- grupos de credenciais

    pub fn credential_groups(&self) -> Result<Vec<CredentialGroup>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare("SELECT id, name FROM credential_groups ORDER BY name COLLATE NOCASE")?;
        let rows = stmt.query_map([], |row| {
            Ok(CredentialGroup {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn create_credential_group(&self, name: &str) -> Result<CredentialGroup> {
        let name = group_name(name)?;
        let conn = self.conn();
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM credential_groups", [], |row| {
            row.get(0)
        })?;
        if count >= MAX_CREDENTIAL_GROUPS {
            return Err(StoreError::Conflict("grupos de credenciais demais"));
        }
        conn.execute(
            "INSERT INTO credential_groups (name, created_at) VALUES (?1, ?2)",
            params![name, now()],
        )
        .map_err(|e| constraint(e, "já existe um grupo com esse nome", "grupo inválido"))?;
        Ok(CredentialGroup {
            id: conn.last_insert_rowid(),
            name,
        })
    }

    pub fn rename_credential_group(&self, id: Id, name: &str) -> Result<()> {
        let name = group_name(name)?;
        let changed = self
            .conn()
            .execute(
                "UPDATE credential_groups SET name = ?1 WHERE id = ?2",
                params![name, id],
            )
            .map_err(|e| constraint(e, "já existe um grupo com esse nome", "grupo inválido"))?;
        found(changed)
    }

    /// Apaga o grupo; os logins dele ficam sem grupo (nada é apagado do cofre).
    pub fn delete_credential_group(&self, id: Id) -> Result<()> {
        let changed = self
            .conn()
            .execute("DELETE FROM credential_groups WHERE id = ?1", [id])?;
        found(changed)
    }

    /// Libera (ou não) a credencial para ser digitada em sessão Telnet, em texto puro.
    pub fn set_credential_telnet(&self, id: Id, enabled: bool) -> Result<()> {
        let changed = self.conn().execute(
            "UPDATE credentials SET telnet = ?1 WHERE id = ?2",
            params![enabled, id],
        )?;
        found(changed)
    }

    /// Comando digitado depois de entrar no Telnet; `None` apaga.
    pub fn set_credential_after_login(&self, id: Id, command: Option<&str>) -> Result<()> {
        let command = command.map(after_login_command).transpose()?.flatten();
        let changed = self.conn().execute(
            "UPDATE credentials SET after_login = ?1 WHERE id = ?2",
            params![command, id],
        )?;
        found(changed)
    }

    pub fn credential(&self, id: Id) -> Result<Credential> {
        self.conn()
            .query_row(
                "SELECT id, name, username, telnet, after_login, group_id, key_path FROM credentials WHERE id = ?1",
                [id],
                credential_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound)
    }

    pub fn credentials(&self) -> Result<Vec<Credential>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, name, username, telnet, after_login, group_id, key_path FROM credentials ORDER BY name",
        )?;
        let rows = stmt.query_map([], credential_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn update_credential(&self, id: Id, name: &str, username: &str) -> Result<()> {
        let name = text(name, MAX_NAME, "nome da credencial")?;
        let username = text(username, MAX_USERNAME, "usuário")?;
        let changed = self
            .conn()
            .execute(
                "UPDATE credentials SET name = ?1, username = ?2 WHERE id = ?3",
                params![name, username, id],
            )
            .map_err(|e| {
                constraint(
                    e,
                    "já existe uma credencial com esse nome",
                    "credencial inválida",
                )
            })?;
        found(changed)
    }

    /// Copia os segredos (senha, `enable`, passphrase) de cada credencial do cofre `source` para
    /// o cofre atual, quando faltam aqui e existem lá. Idempotente: não apaga nada em `source`
    /// nem sobrescreve um segredo já presente aqui; nunca registra o valor. Devolve quantos
    /// copiou. Usada na migração de marca, em que o banco é copiado mas as senhas ficam no cofre
    /// sob o nome antigo do app.
    pub fn migrate_secrets_from(&self, source: &dyn SecretStore) -> Result<usize> {
        let keys: Vec<String> = {
            let conn = self.conn();
            let ids: Vec<Id> = conn
                .prepare("SELECT id FROM credentials")?
                .query_map([], |row| row.get(0))?
                .collect::<std::result::Result<_, _>>()?;
            let mut keys = Vec::with_capacity(ids.len() * 3);
            for id in ids {
                keys.push(credential_secret_key(&conn, id)?);
                keys.push(enable_secret_key(&conn, id)?);
                keys.push(passphrase_secret_key(&conn, id)?);
            }
            keys
        };
        let mut copied = 0;
        for key in keys {
            if self.secrets.get(&key)?.is_some() {
                continue;
            }
            if let Some(value) = source.get(&key)? {
                self.secrets.set(&key, value.expose())?;
                copied += 1;
            }
        }
        Ok(copied)
    }

    /// Troca a senha. Vale para todos os hosts que usam a credencial.
    pub fn set_credential_password(&self, id: Id, password: &str) -> Result<()> {
        check_password(password)?;
        let key = credential_secret_key(&self.conn(), id)?;
        self.secrets.set(&key, password)
    }

    /// Senha da credencial, para o backend autenticar. **Nunca** devolver para a UI.
    pub fn credential_password(&self, id: Id) -> Result<Option<SecretString>> {
        let key = credential_secret_key(&self.conn(), id)?;
        self.secrets.get(&key)
    }

    /// Se há senha salva (para a UI mostrar "senha salva" sem ver o valor). O keyring não tem
    /// consulta de existência sem ler o valor; a cópia lida é zerada ao sair daqui.
    pub fn credential_has_password(&self, id: Id) -> Result<bool> {
        Ok(self.credential_password(id)?.is_some())
    }

    pub fn forget_credential_password(&self, id: Id) -> Result<()> {
        let key = credential_secret_key(&self.conn(), id)?;
        self.secrets.delete(&key)
    }

    /// Senha do `enable` (Cisco e parecidos), no cofre, separada da senha de login. Vale para
    /// todos os hosts da credencial.
    pub fn set_credential_enable(&self, id: Id, secret: &str) -> Result<()> {
        check_typed_secret(secret)?;
        let key = enable_secret_key(&self.conn(), id)?;
        self.secrets.set(&key, secret)
    }

    /// Senha do `enable`, para o backend digitar na sessão. **Nunca** devolver para a UI.
    pub fn credential_enable(&self, id: Id) -> Result<Option<SecretString>> {
        let key = enable_secret_key(&self.conn(), id)?;
        self.secrets.get(&key)
    }

    pub fn credential_has_enable(&self, id: Id) -> Result<bool> {
        Ok(self.credential_enable(id)?.is_some())
    }

    pub fn forget_credential_enable(&self, id: Id) -> Result<()> {
        let key = enable_secret_key(&self.conn(), id)?;
        self.secrets.delete(&key)
    }

    /// Apaga as senhas e depois a credencial. Se o cofre falhar, a credencial continua no banco
    /// (dá para tentar de novo). Hosts que a usavam ficam sem credencial (pedem login).
    pub fn delete_credential(&self, id: Id) -> Result<()> {
        let conn = self.conn();
        // Tenta todas as entradas mesmo que uma falhe: nada fica órfão no cofre.
        let enable = self.secrets.delete(&enable_secret_key(&conn, id)?);
        let passphrase = self.secrets.delete(&passphrase_secret_key(&conn, id)?);
        self.secrets.delete(&credential_secret_key(&conn, id)?)?;
        enable?;
        passphrase?;
        let changed = conn.execute("DELETE FROM credentials WHERE id = ?1", [id])?;
        found(changed)
    }

    /// Credencial do host acessado por último: pré-preenche o login de um IP novo.
    pub fn last_used_credential(&self) -> Result<Option<Credential>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT c.id, c.name, c.username, c.telnet, c.after_login, c.group_id, c.key_path FROM hosts h \
                 JOIN credentials c ON c.id = h.credential_id \
                 WHERE h.last_used_at IS NOT NULL \
                 ORDER BY h.last_used_at DESC, h.id DESC LIMIT 1",
                [],
                credential_row,
            )
            .optional()?)
    }

    // ----------------------------------------------------------------- hosts

    pub fn create_host(&self, new: &NewHost<'_>) -> Result<Host> {
        let address = normalize_address(new.address)?;
        check_port(new.port)?;
        let description = new
            .description
            .map(|d| text(d, MAX_DESCRIPTION, "description"))
            .transpose()?;
        let source = description.as_ref().map(|_| DescriptionSource::Manual);
        let conn = self.conn();
        conn.execute(
            "INSERT INTO hosts (address, port, protocol, credential_id, folder_id, description, \
             description_source, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                address,
                new.port,
                new.protocol,
                new.credential_id,
                new.folder_id,
                description,
                source,
                now()
            ],
        )
        .map_err(|e| {
            constraint(
                e,
                "esse host já está cadastrado",
                "credencial ou pasta não existe",
            )
        })?;
        let id = conn.last_insert_rowid();
        drop(conn);
        self.host(id)
    }

    pub fn host(&self, id: Id) -> Result<Host> {
        self.conn()
            .query_row(
                &format!("SELECT {HOST_COLUMNS} FROM hosts WHERE id = ?1"),
                [id],
                host_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound)
    }

    /// Procura pelo endereço (normalizado), porta e protocolo.
    pub fn find_host(&self, address: &str, port: u16, protocol: Protocol) -> Result<Option<Host>> {
        let address = normalize_address(address)?;
        Ok(self
            .conn()
            .query_row(
                &format!(
                    "SELECT {HOST_COLUMNS} FROM hosts \
                     WHERE address = ?1 AND port = ?2 AND protocol = ?3"
                ),
                params![address, port, protocol],
                host_row,
            )
            .optional()?)
    }

    pub fn hosts(&self) -> Result<Vec<Host>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!(
            "SELECT {HOST_COLUMNS} FROM hosts ORDER BY COALESCE(description, address), port"
        ))?;
        let rows = stmt.query_map([], host_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_host_credential(&self, id: Id, credential_id: Option<Id>) -> Result<()> {
        let changed = self
            .conn()
            .execute(
                "UPDATE hosts SET credential_id = ?1 WHERE id = ?2",
                params![credential_id, id],
            )
            .map_err(|e| constraint(e, "conflito", "credencial não existe"))?;
        found(changed)
    }

    pub fn move_host(&self, id: Id, folder_id: Option<Id>) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let changed = tx
            .execute(
                // Em outra pasta, a ordem da antiga não vale: vai para o fim.
                "UPDATE hosts SET folder_id = ?1, position = NULL WHERE id = ?2",
                params![folder_id, id],
            )
            .map_err(|e| constraint(e, "conflito", "pasta não existe"))?;
        // Movido para onde tinha atalho: o atalho vira o próprio host.
        tx.execute(
            "DELETE FROM host_shortcuts WHERE host_id = ?1 AND folder_id IS ?2",
            params![id, folder_id],
        )?;
        tx.commit()?;
        found(changed)
    }

    /// Grava a ordem dos itens de uma pasta (`None` = raiz), na ordem de `items`. Todos precisam
    /// estar nessa pasta; senão nada muda.
    pub fn reorder(&self, parent_id: Option<Id>, items: &[OrderItem]) -> Result<()> {
        if items.is_empty() || items.len() > MAX_ORDER_ITEMS {
            return Err(StoreError::Invalid("ordem"));
        }
        let mut seen = std::collections::HashSet::new();
        if !items.iter().all(|item| seen.insert(*item)) {
            return Err(StoreError::Invalid("ordem com item repetido"));
        }
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for (position, item) in items.iter().enumerate() {
            let position = position as i64;
            let changed = match *item {
                OrderItem::Folder(id) => tx.execute(
                    "UPDATE folders SET position = ?1 WHERE id = ?2 AND parent_id IS ?3",
                    params![position, id, parent_id],
                )?,
                OrderItem::Host(id) => tx.execute(
                    "UPDATE hosts SET position = ?1 WHERE id = ?2 AND folder_id IS ?3",
                    params![position, id, parent_id],
                )?,
                OrderItem::Shortcut(host_id) => tx.execute(
                    "UPDATE host_shortcuts SET position = ?1 WHERE host_id = ?2 AND folder_id IS ?3",
                    params![position, host_id, parent_id],
                )?,
            };
            if changed == 0 {
                // Item de outra pasta (ou apagado): o `tx` sai sem commit.
                return Err(StoreError::Invalid("ordem com item de outra pasta"));
            }
        }
        tx.commit()?;
        Ok(())
    }

    // ---------------------------------------------------------------- atalhos

    /// Faz o host aparecer também na pasta `folder_id`.
    pub fn add_shortcut(&self, folder_id: Id, host_id: Id) -> Result<()> {
        let conn = self.conn();
        let home: Option<Option<Id>> = conn
            .query_row(
                "SELECT folder_id FROM hosts WHERE id = ?1",
                [host_id],
                |row| row.get(0),
            )
            .optional()?;
        match home {
            None => return Err(StoreError::NotFound),
            Some(Some(home)) if home == folder_id => {
                return Err(StoreError::Conflict("o host já está nessa pasta"));
            }
            Some(_) => {}
        }
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM host_shortcuts WHERE host_id = ?1",
            [host_id],
            |row| row.get(0),
        )?;
        // Mesmo teto da coluna `atalhos` do CSV: o que se exporta sempre volta.
        if count >= crate::import::MAX_SHORTCUTS as i64 {
            return Err(StoreError::Conflict("o host já tem 20 atalhos"));
        }
        conn.execute(
            "INSERT INTO host_shortcuts (folder_id, host_id, created_at) VALUES (?1, ?2, ?3)",
            params![folder_id, host_id, now()],
        )
        .map_err(|e| constraint(e, "o atalho já existe nessa pasta", "pasta não existe"))?;
        Ok(())
    }

    /// Tira o atalho. O host continua na pasta dele.
    pub fn remove_shortcut(&self, folder_id: Id, host_id: Id) -> Result<()> {
        let changed = self.conn().execute(
            "DELETE FROM host_shortcuts WHERE folder_id = ?1 AND host_id = ?2",
            params![folder_id, host_id],
        )?;
        found(changed)
    }

    pub fn shortcuts(&self) -> Result<Vec<Shortcut>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT folder_id, host_id, position FROM host_shortcuts ORDER BY folder_id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(Shortcut {
                folder_id: row.get(0)?,
                host_id: row.get(1)?,
                position: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Description digitada pelo usuário (`None` limpa). Passa a valer como manual.
    pub fn set_description(&self, id: Id, description: Option<&str>) -> Result<()> {
        let description = description
            .map(|d| text(d, MAX_DESCRIPTION, "description"))
            .transpose()?;
        let source = description.as_ref().map(|_| DescriptionSource::Manual);
        let changed = self.conn().execute(
            "UPDATE hosts SET description = ?1, description_source = ?2 WHERE id = ?3",
            params![description, source, id],
        )?;
        found(changed)
    }

    /// Nome detectado pelo prompt. Só grava se o host não tem description manual.
    /// Devolve `true` se gravou.
    pub fn apply_detected_description(&self, id: Id, name: &str) -> Result<bool> {
        let name = detected_name(name)?;
        let conn = self.conn();
        let changed = conn.execute(
            "UPDATE hosts SET \
             previous_description = CASE WHEN description <> ?1 COLLATE NOCASE \
             THEN description ELSE previous_description END, \
             description = ?1, description_source = 'prompt', detected_name = ?1 \
             WHERE id = ?2 AND (description_source IS NULL OR description_source = 'prompt')",
            params![name, id],
        )?;
        if changed == 0 {
            // Distingue "host não existe" de "tem description manual".
            let exists: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM hosts WHERE id = ?1)",
                [id],
                |row| row.get(0),
            )?;
            return if exists {
                Ok(false)
            } else {
                Err(StoreError::NotFound)
            };
        }
        Ok(true)
    }

    /// Registra o nome visto no prompt e diz o que a UI deve fazer. `generic` = nome de
    /// fábrica (`Router`): nunca vira description.
    ///
    /// Com nome **digitado**, só há pergunta quando o prompt muda em relação ao último acesso:
    /// um apelido diferente do hostname não gera aviso toda vez.
    ///
    /// Em host **Telnet**, nome que muda sempre gera pergunta, mesmo que o salvo tenha vindo do
    /// prompt: não há host key para avisar que o IP passou para outro equipamento.
    pub fn note_detected_name(&self, id: Id, name: &str, generic: bool) -> Result<NameOutcome> {
        let name = detected_name(name)?;
        let (description, source, last, protocol): (
            Option<String>,
            Option<DescriptionSource>,
            Option<String>,
            Protocol,
        ) = self
            .conn()
            .query_row(
                "SELECT description, description_source, detected_name, protocol FROM hosts \
                 WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?
            .ok_or(StoreError::NotFound)?;
        if generic {
            if last.is_none() {
                self.set_detected_name(id, &name)?;
            }
            return Ok(match description {
                None => NameOutcome::NeedsName,
                Some(_) => NameOutcome::Unchanged,
            });
        }
        let same = |other: &str| other.eq_ignore_ascii_case(&name);
        match (description, source) {
            (Some(saved), Some(DescriptionSource::Prompt))
                if protocol == Protocol::Telnet && !same(&saved) =>
            {
                // `last` igual ao novo = o usuário já respondeu "manter" para este nome.
                Ok(if last.as_deref().is_some_and(same) {
                    NameOutcome::Unchanged
                } else {
                    NameOutcome::Differs { saved }
                })
            }
            (Some(saved), Some(DescriptionSource::Manual)) => {
                if same(&saved) || last.as_deref().is_none_or(same) {
                    self.set_detected_name(id, &name)?;
                    Ok(NameOutcome::Unchanged)
                } else {
                    Ok(NameOutcome::Differs { saved })
                }
            }
            _ => Ok(if self.apply_detected_description(id, &name)? {
                NameOutcome::Saved
            } else {
                NameOutcome::Unchanged
            }),
        }
    }

    /// Resposta a [`NameOutcome::Differs`]: `accept` troca o nome salvo pelo do prompt (o
    /// antigo fica em `previous_description`); senão mantém e não pergunta mais por esse nome.
    pub fn resolve_detected_name(&self, id: Id, name: &str, accept: bool) -> Result<()> {
        let name = detected_name(name)?;
        if !accept {
            return self.set_detected_name(id, &name);
        }
        let changed = self.conn().execute(
            "UPDATE hosts SET previous_description = COALESCE(description, previous_description), \
             description = ?1, description_source = 'prompt', detected_name = ?1 WHERE id = ?2",
            params![name, id],
        )?;
        found(changed)
    }

    fn set_detected_name(&self, id: Id, name: &str) -> Result<()> {
        let changed = self.conn().execute(
            "UPDATE hosts SET detected_name = ?1 WHERE id = ?2",
            params![name, id],
        )?;
        found(changed)
    }

    /// O endereço agora é de **outro equipamento**: troca a host key e apaga tudo o que era do
    /// antigo (nome, credencial, algoritmos legados, histórico de sessão), numa transação só. O nome antigo fica em
    /// `previous_description`.
    ///
    /// Só chamar depois que o usuário viu e **aceitou** a chave nova. `previous` é a chave que
    /// estava registrada quando ele decidiu: se mudou nesse meio tempo, dá conflito.
    pub fn replace_equipment(
        &self,
        previous: &KnownHost,
        key_type: &str,
        fingerprint: &str,
    ) -> Result<()> {
        let key_type = text(key_type, MAX_KEY_FIELD, "tipo da host key")?;
        let fingerprint = text(fingerprint, MAX_KEY_FIELD, "fingerprint")?;
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let replaced = tx.execute(
            "UPDATE known_hosts SET key_type = ?1, fingerprint = ?2, first_seen_at = ?3 \
             WHERE address = ?4 AND port = ?5 AND key_type = ?6 AND fingerprint = ?7",
            params![
                key_type,
                fingerprint,
                now(),
                previous.address,
                previous.port,
                previous.key_type,
                previous.fingerprint
            ],
        )?;
        if replaced == 0 {
            return Err(StoreError::Conflict("a host key registrada mudou"));
        }
        tx.execute(
            "UPDATE hosts SET previous_description = COALESCE(description, previous_description), \
             description = NULL, description_source = NULL, detected_name = NULL, \
             credential_id = NULL, legacy_algorithms = 0, history = 0 \
             WHERE address = ?1 AND port = ?2 AND protocol = ?3",
            params![previous.address, previous.port, Protocol::Ssh],
        )?;
        // O histórico é do equipamento antigo. A varredura apaga os arquivos.
        tx.execute(
            "DELETE FROM history_sessions WHERE host_id IN \
             (SELECT id FROM hosts WHERE address = ?1 AND port = ?2 AND protocol = ?3)",
            params![previous.address, previous.port, Protocol::Ssh],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Marca o acesso (ordena recentes e define a credencial pré-preenchida).
    pub fn mark_host_used(&self, id: Id) -> Result<()> {
        let changed = self.conn().execute(
            "UPDATE hosts SET last_used_at = ?1 WHERE id = ?2",
            params![now(), id],
        )?;
        found(changed)
    }

    /// Host do endereço/porta/protocolo; cria (sem credencial nem pasta) se não existir.
    pub fn ensure_host(&self, address: &str, port: u16, protocol: Protocol) -> Result<Host> {
        if let Some(host) = self.find_host(address, port, protocol)? {
            return Ok(host);
        }
        match self.create_host(&NewHost {
            address,
            port,
            protocol,
            credential_id: None,
            folder_id: None,
            description: None,
        }) {
            // Outra conexão criou no meio do caminho: usa a dela.
            Err(StoreError::Conflict(_)) => self
                .find_host(address, port, protocol)?
                .ok_or(StoreError::NotFound),
            other => other,
        }
    }

    pub fn set_host_legacy_algorithms(&self, id: Id, enabled: bool) -> Result<()> {
        let changed = self.conn().execute(
            "UPDATE hosts SET legacy_algorithms = ?1 WHERE id = ?2",
            params![enabled, id],
        )?;
        found(changed)
    }

    /// Registra um login digitado que **já autenticou** (ADR-0003, credencial compartilhada).
    ///
    /// Credencial escolhida:
    /// 1. a do host, se tem o mesmo usuário;
    /// 2. senão, a credencial com esse usuário usada mais recentemente;
    /// 3. senão, uma nova com o nome do usuário (`usuario`, `usuario (2)`…).
    ///
    /// - `save = true`: grava `password` na credencial (vale para todos os hosts dela) e liga
    ///   o host.
    /// - `save = false`: não mexe no cofre. Liga o host só se a credencial não tem senha
    ///   salva ou se a salva é igual à digitada; se for **outra** senha, o host fica sem
    ///   credencial (pede login de novo, pré-preenchido), para o app nunca mandar a um
    ///   equipamento a senha de outro sem o usuário ter digitado (revisão da etapa 6).
    ///
    /// Devolve a credencial ligada ao host, ou `None` se o host ficou sem credencial.
    pub fn remember_login(
        &self,
        host_id: Id,
        username: &str,
        password: &str,
        save: bool,
    ) -> Result<Option<Credential>> {
        let username = text(username, MAX_USERNAME, "usuário")?;
        check_password(password)?;
        let host = self.host(host_id)?;
        let current = host
            .credential_id
            .map(|id| self.credential(id))
            .transpose()?
            .filter(|c| c.username == username && c.key_path.is_none());
        let existing = match current {
            Some(c) => Some(c),
            None => self.credential_by_username(&username)?,
        };
        let link = match existing {
            Some(c) if save => {
                self.set_credential_password(c.id, password)?;
                Some(c)
            }
            Some(c) => {
                let compatible = match self.credential_password(c.id)? {
                    None => true,
                    Some(saved) => saved.expose() == password,
                };
                compatible.then_some(c)
            }
            None => Some(self.create_login_credential(
                &username,
                &username,
                save.then_some(password),
            )?),
        };
        let link_id = link.as_ref().map(|c| c.id);
        if host.credential_id != link_id {
            self.set_host_credential(host_id, link_id)?;
        }
        Ok(link)
    }

    /// Registra um login por chave que **já autenticou**: liga o host à credencial com o mesmo
    /// usuário e arquivo, ou cria uma (`usuario (arquivo)`). `passphrase` = senha da chave a
    /// guardar no cofre; `None` = não mexe no cofre.
    pub fn remember_key_login(
        &self,
        host_id: Id,
        username: &str,
        key_path: &str,
        passphrase: Option<&str>,
    ) -> Result<Credential> {
        let username = text(username, MAX_USERNAME, "usuário")?;
        let key_path = text(key_path, MAX_KEY_PATH, "arquivo da chave")?;
        let host = self.host(host_id)?;
        let same = |c: &Credential| {
            c.username == username && c.key_path.as_deref() == Some(key_path.as_str())
        };
        let all = self.credentials()?;
        let mut credential = match all
            .iter()
            .find(|c| host.credential_id == Some(c.id) && same(c))
            .or_else(|| all.iter().find(|c| same(c)))
        {
            Some(c) => c.clone(),
            None => {
                let file = key_path.rsplit(['\\', '/']).next().unwrap_or(&key_path);
                self.create_login_credential(&format!("{username} ({file})"), &username, None)?
            }
        };
        self.set_credential_key(credential.id, &key_path, passphrase)?;
        credential.key_path = Some(key_path);
        if host.credential_id != Some(credential.id) {
            self.set_host_credential(host_id, Some(credential.id))?;
        }
        Ok(credential)
    }

    /// Credencial com esse usuário e senha: a usada mais recentemente; empate, a mais antiga.
    fn credential_by_username(&self, username: &str) -> Result<Option<Credential>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT c.id, c.name, c.username, c.telnet, c.after_login, c.group_id, c.key_path FROM credentials c \
                 LEFT JOIN hosts h ON h.credential_id = c.id \
                 WHERE c.username = ?1 AND c.key_path IS NULL \
                 GROUP BY c.id \
                 ORDER BY MAX(h.last_used_at) IS NULL, MAX(h.last_used_at) DESC, c.id \
                 LIMIT 1",
                [username],
                credential_row,
            )
            .optional()?)
    }

    /// Cria a credencial com o nome `base` ou, se já existe, `base (2)`, `base (3)`…
    fn create_login_credential(
        &self,
        base: &str,
        username: &str,
        password: Option<&str>,
    ) -> Result<Credential> {
        for attempt in 1..=MAX_NAME_ATTEMPTS {
            let name = if attempt == 1 {
                base.chars().take(MAX_NAME).collect::<String>()
            } else {
                let suffix = format!(" ({attempt})");
                let base: String = base
                    .chars()
                    .take(MAX_NAME - suffix.chars().count())
                    .collect();
                format!("{}{suffix}", base.trim_end())
            };
            match self.create_credential(&name, username, password) {
                Err(StoreError::Conflict(_)) => continue,
                other => return other,
            }
        }
        Err(StoreError::Conflict(
            "já existem credenciais demais com esse usuário",
        ))
    }

    pub fn delete_host(&self, id: Id) -> Result<()> {
        let changed = self
            .conn()
            .execute("DELETE FROM hosts WHERE id = ?1", [id])?;
        found(changed)
    }

    // ------------------------------------------------------------- host keys

    pub fn check_host_key(
        &self,
        address: &str,
        port: u16,
        key_type: &str,
        fingerprint: &str,
    ) -> Result<HostKeyCheck> {
        let known = self.known_host(address, port)?;
        Ok(match known {
            None => HostKeyCheck::Unknown,
            Some(known) if known.key_type == key_type && known.fingerprint == fingerprint => {
                HostKeyCheck::Trusted
            }
            Some(known) => HostKeyCheck::Changed { known },
        })
    }

    pub fn known_host(&self, address: &str, port: u16) -> Result<Option<KnownHost>> {
        let address = normalize_address(address)?;
        Ok(self
            .conn()
            .query_row(
                "SELECT address, port, key_type, fingerprint, first_seen_at FROM known_hosts \
                 WHERE address = ?1 AND port = ?2",
                params![address, port],
                |row| {
                    Ok(KnownHost {
                        address: row.get(0)?,
                        port: row.get(1)?,
                        key_type: row.get(2)?,
                        fingerprint: row.get(3)?,
                        first_seen_at: row.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    /// Registra a host key aceita pelo usuário. **Não substitui** uma existente: para trocar,
    /// o usuário precisa esquecer a antiga de propósito ([`Store::forget_host_key`]).
    pub fn trust_host_key(
        &self,
        address: &str,
        port: u16,
        key_type: &str,
        fingerprint: &str,
    ) -> Result<()> {
        let address = normalize_address(address)?;
        check_port(port)?;
        let key_type = text(key_type, MAX_KEY_FIELD, "tipo da host key")?;
        let fingerprint = text(fingerprint, MAX_KEY_FIELD, "fingerprint")?;
        self.conn()
            .execute(
                "INSERT INTO known_hosts (address, port, key_type, fingerprint, first_seen_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![address, port, key_type, fingerprint, now()],
            )
            .map_err(|e| {
                constraint(
                    e,
                    "já existe host key registrada para esse endereço",
                    "conflito",
                )
            })?;
        Ok(())
    }

    /// Esquece a host key (ação explícita do usuário). Idempotente.
    ///
    /// Também desliga a credencial do host: a próxima chave pode ser de outro equipamento, e a
    /// senha salva não pode ir para ele sem o usuário digitar.
    pub fn forget_host_key(&self, address: &str, port: u16) -> Result<()> {
        let address = normalize_address(address)?;
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM known_hosts WHERE address = ?1 AND port = ?2",
            params![address, port],
        )?;
        tx.execute(
            "UPDATE hosts SET credential_id = NULL \
             WHERE address = ?1 AND port = ?2 AND protocol = ?3",
            params![address, port, Protocol::Ssh],
        )?;
        tx.commit()?;
        Ok(())
    }
}

// ------------------------------------------------------------------ apoio

/// Chave do segredo no cofre: `credential:<secret_ref>` (aleatório, ver schema).
fn credential_secret_key(conn: &Connection, id: Id) -> Result<String> {
    let secret_ref: String = conn
        .query_row(
            "SELECT secret_ref FROM credentials WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or(StoreError::NotFound)?;
    Ok(format!("credential:{secret_ref}"))
}

/// Chave da senha da chave privada: a mesma da credencial, com sufixo.
fn passphrase_secret_key(conn: &Connection, id: Id) -> Result<String> {
    Ok(format!("{}:passphrase", credential_secret_key(conn, id)?))
}

/// Chave da senha do `enable`: a mesma da credencial, com sufixo.
fn enable_secret_key(conn: &Connection, id: Id) -> Result<String> {
    Ok(format!("{}:enable", credential_secret_key(conn, id)?))
}

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn found(changed: usize) -> Result<()> {
    if changed == 0 {
        Err(StoreError::NotFound)
    } else {
        Ok(())
    }
}

/// Valida um nome de usuário de login (mesma regra usada ao salvar): sem espaços nas pontas,
/// não vazio, até 128 caracteres, sem controle nem caracteres invisíveis/bidi. Devolve o
/// usuário sem os espaços das pontas.
pub fn check_username(username: &str) -> Result<String> {
    text(username, MAX_USERNAME, "usuário")
}

/// Texto curto de usuário: sem espaços nas pontas, não vazio, sem caracteres de controle.
/// Também recusa caracteres invisíveis e de direção de texto (bidi), que permitem disfarçar
/// um nome na tela (ex.: U+202E inverte o texto).
pub(crate) fn text(value: &str, max: usize, what: &'static str) -> Result<String> {
    let value = value.trim();
    if value.is_empty()
        || value.chars().count() > max
        || value.chars().any(|c| c.is_control() || is_invisible(c))
    {
        return Err(StoreError::Invalid(what));
    }
    Ok(value.to_owned())
}

/// Formatação invisível (Unicode Cf) mais usada para spoofing: zero-width, bidi, BOM.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}'
            | '\u{FEFF}'
    )
}

/// Nome detectado vem do equipamento remoto (não confiável): lista fechada de caracteres
/// ASCII de hostname, até 64. Espaço só um por vez, entre palavras (RouterOS).
fn detected_name(name: &str) -> Result<String> {
    let name = name.trim();
    let allowed = |c: char| c.is_ascii_alphanumeric() || "._:/()@+- ".contains(c);
    if name.is_empty()
        || name.contains("  ")
        || name.len() > MAX_DETECTED
        || !name.chars().all(allowed)
    {
        return Err(StoreError::Invalid("nome detectado"));
    }
    Ok(name.to_owned())
}

/// Endereço: IP ou hostname ASCII, em minúsculas (`Router.local` = `router.local`), sem `-`
/// no início (nunca vira opção de linha de comando) e IPv6 sem colchetes (`[::1]` = `::1`).
///
/// Público para quem conecta usar exatamente o mesmo endereço que fica no banco (a host key
/// é registrada por endereço normalizado).
pub fn normalize_address(address: &str) -> Result<String> {
    let mut address = address.trim();
    if let Some(inner) = address.strip_prefix('[').and_then(|a| a.strip_suffix(']')) {
        address = inner;
    }
    let allowed = |c: char| c.is_ascii_alphanumeric() || ".-:_%".contains(c);
    if address.is_empty()
        || address.len() > MAX_ADDRESS
        || address.starts_with('-')
        || !address.chars().all(allowed)
    {
        return Err(StoreError::Invalid("endereço"));
    }
    Ok(address.to_ascii_lowercase())
}

fn check_port(port: u16) -> Result<()> {
    if port == 0 {
        return Err(StoreError::Invalid("porta"));
    }
    Ok(())
}

/// Senha: qualquer conteúdo, mas não vazia e com limite de tamanho.
fn check_password(password: &str) -> Result<()> {
    if password.is_empty() || password.len() > MAX_PASSWORD {
        return Err(StoreError::Invalid("senha"));
    }
    Ok(())
}

/// Senha que será **digitada** no terminal: sem caractere de controle (uma quebra de linha viraria
/// um segundo comando no equipamento).
fn check_typed_secret(secret: &str) -> Result<()> {
    check_password(secret)?;
    if secret.chars().any(char::is_control) {
        return Err(StoreError::Invalid("senha (tem caractere de controle)"));
    }
    Ok(())
}

/// Comando depois do login: uma linha só (sem Enter no meio), até 200 caracteres. Vazio = nenhum.
pub fn after_login_command(command: &str) -> Result<Option<String>> {
    let command = command.trim();
    if command.is_empty() {
        return Ok(None);
    }
    // `;` encadeia comandos em Linux e MikroTik.
    if command.chars().count() > 200
        || command.chars().any(char::is_control)
        || command.contains(';')
    {
        return Err(StoreError::Invalid("comando depois do login"));
    }
    if !is_read_only(command) {
        return Err(StoreError::Invalid(
            "comando depois do login (só leitura: show, display, terminal length ou export)",
        ));
    }
    Ok(Some(command.to_owned()))
}

/// Comando que só mostra: roda sozinho, no modo enable, em todos os hosts do login (e pode vir
/// de um arquivo importado). `reload`, `conf t`, `copy`… nunca.
fn is_read_only(command: &str) -> bool {
    // Nada de shell nem de redirecionar para arquivo (`>`, `$(...)`, aspas, crase).
    if command
        .chars()
        .any(|c| matches!(c, '>' | '<' | '&' | '$' | '`' | '"' | '\'' | '\\' | ';'))
    {
        return false;
    }
    let lower = command.to_lowercase();
    let mut parts = lower.split('|');
    let base = parts.next().unwrap_or("");
    // Pipe só com filtro de leitura: `redirect`, `tee`, `append` gravam no equipamento.
    if !parts.all(is_read_only_filter) {
        return false;
    }
    let mut words = base.split_whitespace();
    let first = words.next();
    // O primeiro argumento é uma palavra-chave (`run`, `interface`): `sh -c ...` ou
    // `sh script.sh` num servidor Linux executariam qualquer coisa.
    if base
        .split_whitespace()
        .nth(1)
        .is_some_and(|arg| arg.starts_with('-') || arg.contains(['/', '.']))
    {
        return false;
    }
    // MikroTik: `export` mostra a configuração na tela. Só com opções de formato: `file=` gravaria
    // um arquivo na RB.
    if matches!(first, Some("export" | "/export")) {
        return words.all(|w| matches!(w, "terse" | "verbose" | "compact"));
    }
    // Nokia SR OS: só esse `admin` mostra a configuração; os outros mexem no equipamento.
    if first == Some("admin") {
        return words.eq(["display-config"]);
    }
    match (first, words.next()) {
        (Some("show" | "sh" | "sho" | "display" | "dis" | "disp"), _) => true,
        (Some("terminal" | "term"), Some(next)) => {
            next.starts_with("len") || next.starts_with("wid")
        }
        (Some("screen-length"), _) => true,
        _ => false,
    }
}

/// Filtro depois do `|` que só filtra a tela: include, exclude, begin, section, count, no-more
/// (abreviados também, como `i`, `inc`, `ex`, `b`, `sec`).
fn is_read_only_filter(segment: &str) -> bool {
    let word = segment.split_whitespace().next().unwrap_or("");
    !word.is_empty()
        && (["include", "exclude", "begin", "section", "count"]
            .iter()
            .any(|f| f.starts_with(word))
            || word == "no-more")
}

/// Traduz violação de UNIQUE/FK em mensagem de negócio; o resto vira erro de banco.
fn constraint(e: rusqlite::Error, unique: &'static str, foreign_key: &'static str) -> StoreError {
    if let rusqlite::Error::SqliteFailure(failure, _) = &e {
        match failure.extended_code.get() {
            rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE
            | rusqlite::ffi::SQLITE_CONSTRAINT_PRIMARYKEY => {
                return StoreError::Conflict(unique);
            }
            // `ON DELETE RESTRICT` reporta a FK como TRIGGER (1811); o schema não tem triggers.
            rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY
            | rusqlite::ffi::SQLITE_CONSTRAINT_TRIGGER => {
                return StoreError::Conflict(foreign_key);
            }
            _ => {}
        }
    }
    StoreError::Db(e)
}

fn credential_row(row: &Row<'_>) -> rusqlite::Result<Credential> {
    Ok(Credential {
        id: row.get(0)?,
        name: row.get(1)?,
        username: row.get(2)?,
        telnet: row.get(3)?,
        after_login: row.get(4)?,
        group_id: row.get(5)?,
        key_path: row.get(6)?,
    })
}

fn host_row(row: &Row<'_>) -> rusqlite::Result<Host> {
    Ok(Host {
        id: row.get(0)?,
        address: row.get(1)?,
        port: row.get(2)?,
        protocol: row.get(3)?,
        credential_id: row.get(4)?,
        folder_id: row.get(5)?,
        description: row.get(6)?,
        description_source: row.get(7)?,
        last_used_at: row.get(8)?,
        created_at: row.get(9)?,
        legacy_algorithms: row.get(10)?,
        previous_description: row.get(11)?,
        position: row.get(12)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::unwrap_used)]
    fn migra_segredos_do_cofre_antigo() {
        let store = Store::open_in_memory(Box::new(crate::MemorySecretStore::new())).unwrap();
        // Login sem senha aqui, como fica após copiar só o banco na migração de marca.
        let cred = store
            .create_login_with("SW", "noc", None, None, false, None, LoginGroup::None)
            .unwrap();
        // O cofre antigo guarda a senha e o enable sob as chaves dessa credencial.
        let antigo = crate::MemorySecretStore::new();
        antigo
            .set(
                &credential_secret_key(&store.conn(), cred.id).unwrap(),
                "senha-antiga",
            )
            .unwrap();
        antigo
            .set(
                &enable_secret_key(&store.conn(), cred.id).unwrap(),
                "enable-antigo",
            )
            .unwrap();

        assert_eq!(store.migrate_secrets_from(&antigo).unwrap(), 2);
        assert_eq!(
            store
                .credential_password(cred.id)
                .unwrap()
                .unwrap()
                .expose(),
            "senha-antiga"
        );
        // Idempotente e sem sobrescrever: nada novo para copiar na segunda vez.
        assert_eq!(store.migrate_secrets_from(&antigo).unwrap(), 0);
    }

    #[test]
    fn endereco_normalizado() {
        assert_eq!(
            normalize_address("  Router.LOCAL ").ok(),
            Some("router.local".into())
        );
        assert!(normalize_address("198.51.100.101 22").is_err());
        assert!(normalize_address("").is_err());
        assert!(normalize_address("a\u{1b}b").is_err());
    }

    #[test]
    fn comando_de_depois_so_de_leitura() {
        for ok in [
            "show run",
            "sh run | i hostname",
            "display current",
            "terminal length 0",
            "SHOW VERSION",
            "export",
            "/export terse",
            "export verbose",
        ] {
            assert!(after_login_command(ok).is_ok(), "{ok}");
        }
        for ruim in [
            "reload",
            "conf t",
            "copy run tftp://192.0.2.1/x",
            "write erase",
            "show run; reload",
            "terminal monitor",
            "shutdown",
            "export file=backup",
            "/export show-sensitive",
            "/export terse file=x",
            "exportar",
        ] {
            assert!(after_login_command(ruim).is_err(), "{ruim}");
        }
    }

    #[test]
    fn texto_rejeita_controle_e_excesso() {
        assert!(text("ok", 2, "x").is_ok());
        assert!(text("abc", 2, "x").is_err());
        assert!(text("a\nb", 10, "x").is_err());
        assert!(text("   ", 10, "x").is_err());
    }
}

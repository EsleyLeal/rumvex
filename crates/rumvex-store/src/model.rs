//! Tipos persistidos. Nenhum deles carrega senha (ver ADR-0003).

use rusqlite::ToSql;
use rusqlite::types::{Assign, FromSql, FromSqlError, FromSqlResult, ValueRef};

/// Id de linha do SQLite.
pub type Id = i64;

/// Protocolo de um host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    Ssh,
    Telnet,
}

impl Protocol {
    pub fn default_port(self) -> u16 {
        match self {
            Self::Ssh => 22,
            Self::Telnet => 23,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ssh => "ssh",
            Self::Telnet => "telnet",
        }
    }
}

/// De onde veio a description de um host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DescriptionSource {
    /// Digitada pelo usuário. Nunca é sobrescrita por detecção.
    Manual,
    /// Detectada pelo prompt do equipamento.
    Prompt,
}

impl DescriptionSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Prompt => "prompt",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub id: Id,
    pub name: String,
    pub parent_id: Option<Id>,
    /// Ordem entre as irmãs (arrastar); `None` = por nome, depois das ordenadas.
    pub position: Option<i64>,
}

/// Credencial compartilhada por vários hosts. A senha fica no keyring.
/// O host `host_id` também aparece na pasta `folder_id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    pub folder_id: Id,
    pub host_id: Id,
    /// Ordem dentro da pasta do atalho.
    pub position: Option<i64>,
}

/// Item da árvore numa nova ordem (arrastar).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrderItem {
    Folder(Id),
    Host(Id),
    /// Atalho do host (o id é o do host) na pasta que está sendo ordenada.
    Shortcut(Id),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credential {
    pub id: Id,
    pub name: String,
    pub username: String,
    /// Liberada para ser digitada em sessão Telnet (texto puro).
    pub telnet: bool,
    /// Comando digitado depois de entrar no Telnet (ex.: `show run`).
    pub after_login: Option<String>,
    /// Grupo (ex.: "OLT"); `None` = sem grupo.
    pub group_id: Option<Id>,
    /// Entra no SSH com a chave privada deste arquivo (só o caminho é guardado).
    pub key_path: Option<String>,
}

/// Grupo de credenciais: só organiza a lista (ex.: "OLT", "Cisco").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialGroup {
    pub id: Id,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub id: Id,
    /// IP ou nome, normalizado (sem espaços, minúsculo).
    pub address: String,
    pub port: u16,
    pub protocol: Protocol,
    pub credential_id: Option<Id>,
    pub folder_id: Option<Id>,
    pub description: Option<String>,
    pub description_source: Option<DescriptionSource>,
    /// Segundos desde 1970 (UTC).
    pub last_used_at: Option<i64>,
    pub created_at: i64,
    /// Aceita algoritmos SSH antigos (SHA-1, CBC, 3DES). Desligado por padrão.
    pub legacy_algorithms: bool,
    /// Nome que este endereço tinha antes (equipamento trocado ou renomeado).
    pub previous_description: Option<String>,
    /// Ordem dentro da pasta (arrastar); `None` = por nome, depois dos ordenados.
    pub position: Option<i64>,
}

/// O que fazer com um nome visto no prompt ([`crate::Store::note_detected_name`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameOutcome {
    /// Gravado como nome do host.
    Saved,
    /// Nada a fazer.
    Unchanged,
    /// Prompt genérico e host sem nome: vale pedir um nome ao usuário.
    NeedsName,
    /// O prompt mudou desde o último acesso e o nome salvo foi digitado: perguntar.
    Differs { saved: String },
}

/// Dados para criar um host. A description informada aqui conta como manual.
#[derive(Debug, Clone)]
pub struct NewHost<'a> {
    pub address: &'a str,
    pub port: u16,
    pub protocol: Protocol,
    pub credential_id: Option<Id>,
    pub folder_id: Option<Id>,
    pub description: Option<&'a str>,
}

/// Host key aceita pelo usuário (TOFU).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownHost {
    pub address: String,
    pub port: u16,
    /// Ex.: `ssh-ed25519`.
    pub key_type: String,
    /// Ex.: `SHA256:...`.
    pub fingerprint: String,
    pub first_seen_at: i64,
}

/// Resultado da verificação de host key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostKeyCheck {
    /// Igual à registrada: pode conectar.
    Trusted,
    /// Nunca vista: mostrar o fingerprint e pedir confirmação.
    Unknown,
    /// Diferente da registrada: **bloquear** a conexão.
    Changed { known: KnownHost },
}

fn text_enum<T>(value: ValueRef<'_>, parse: fn(&str) -> Option<T>) -> FromSqlResult<T> {
    parse(value.as_str()?).ok_or(FromSqlError::InvalidType)
}

impl FromSql for Protocol {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        text_enum(value, |s| match s {
            "ssh" => Some(Self::Ssh),
            "telnet" => Some(Self::Telnet),
            _ => None,
        })
    }
}

impl ToSql for Protocol {
    fn to_sql(&self, a: Assign) -> rusqlite::Result<()> {
        self.as_str().to_sql(a)
    }
}

impl FromSql for DescriptionSource {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        text_enum(value, |s| match s {
            "manual" => Some(Self::Manual),
            "prompt" => Some(Self::Prompt),
            _ => None,
        })
    }
}

impl ToSql for DescriptionSource {
    fn to_sql(&self, a: Assign) -> rusqlite::Result<()> {
        self.as_str().to_sql(a)
    }
}

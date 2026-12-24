//! Arquivo de credenciais para levar a outro computador (ex.: o PC de um analista novo).
//!
//! As senhas saem do cofre só **criptografadas** com uma senha do arquivo escolhida por quem
//! exporta: Argon2id deriva a chave (difícil de adivinhar por força bruta) e AES-256-GCM cifra e
//! autentica o conteúdo. Sem a senha do arquivo, nada é legível; arquivo alterado não abre.
//!
//! Formato (versão 1): `MAGIC | versão (1) | m_cost (u32 LE) | t_cost (u32 LE) | p_cost (u32 LE)
//! | sal (16) | nonce (12) | texto cifrado`. O cabeçalho inteiro é o AAD: trocar parâmetro, sal
//! ou nonce invalida o arquivo.
//!
//! O mesmo formato guarda o arquivo de **sessões** (`.npsess`), com outro `MAGIC`: o CSV da
//! exportação de hosts (pastas, nomes, IPs; nunca usuário, senha ou host key). Um tipo de arquivo
//! nunca abre como o outro.

use aes_gcm::Aes256Gcm;
use aes_gcm::aead::{Aead, KeyInit, Nonce, Payload};
use argon2::{Algorithm, Argon2, Params, Version};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::error::{Result, StoreError};
use crate::import::MAX_IMPORT_BYTES;
use crate::model::Id;
use crate::store::{LoginGroup, MAX_CREDENTIAL_GROUPS, Store, group_name};

const MAGIC: &[u8] = b"RUMVEX-CRED\n";
const SESSIONS_MAGIC: &[u8] = b"RUMVEX-SESS\n";
// O cabeçalho tem tamanho fixo: os dois tipos precisam de assinaturas do mesmo tamanho.
const _: () = assert!(SESSIONS_MAGIC.len() == MAGIC.len());
// Cabeçalhos antigos: arquivos .npcred/.npsess exportados pelo NetPilot (nome anterior do app).
// O formato é idêntico; só o MAGIC muda (e é mais longo). O import ainda os aceita.
const LEGACY_MAGIC: &[u8] = b"NETPILOT-CRED\n";
const LEGACY_SESSIONS_MAGIC: &[u8] = b"NETPILOT-SESS\n";
const VERSION: u8 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const HEADER_LEN: usize = MAGIC.len() + 1 + 12 + SALT_LEN + NONCE_LEN;

/// Parâmetros do Argon2id ao exportar: 64 MiB, 3 passadas (recomendação do OWASP para senhas).
const M_COST: u32 = 64 * 1024;
const T_COST: u32 = 3;
const P_COST: u32 = 1;
/// Teto ao importar: um arquivo forjado não faz o app alocar gigabytes nem travar minutos.
const MAX_M_COST: u32 = 256 * 1024;
const MAX_T_COST: u32 = 10;
const MAX_P_COST: u32 = 4;

/// Senha do arquivo: mínimo para não ser trivial de adivinhar.
pub const MIN_FILE_PASSWORD: usize = 12;
const MAX_FILE_PASSWORD: usize = 1024;
/// Tamanho máximo do arquivo de credenciais.
pub const MAX_CREDENTIALS_FILE: usize = 1024 * 1024;
/// Credenciais por arquivo.
const MAX_ENTRIES: usize = 1000;
/// Grupos novos que um arquivo pode criar.
const MAX_NEW_GROUPS: usize = 100;

/// Uma credencial dentro do arquivo. Senhas zeradas ao sair de uso.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    name: String,
    username: String,
    password: Option<String>,
    enable: Option<String>,
    after_login: Option<String>,
    telnet: bool,
    /// Nome do grupo (ex.: "OLT"). Ausente em arquivos antigos e em login sem grupo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    group: Option<String>,
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.password.zeroize();
        self.enable.zeroize();
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Bundle {
    credentials: Vec<Entry>,
}

/// Resultado de uma importação.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CredentialImport {
    /// Nomes criados.
    pub created: Vec<String>,
    /// Nomes que já existiam neste computador: ficaram como estavam.
    pub existing: Vec<String>,
    /// Nomes com dado inválido no arquivo.
    pub invalid: Vec<String>,
}

fn check_file_password(password: &str) -> Result<()> {
    let len = password.chars().count();
    if !(MIN_FILE_PASSWORD..=MAX_FILE_PASSWORD).contains(&len) {
        return Err(StoreError::Invalid(
            "senha do arquivo (mínimo de 12 caracteres)",
        ));
    }
    Ok(())
}

fn derive_key(
    password: &str,
    salt: &[u8],
    m_cost: u32,
    t_cost: u32,
    p_cost: u32,
) -> Result<Zeroizing<[u8; 32]>> {
    let params = Params::new(m_cost, t_cost, p_cost, Some(32))
        .map_err(|_| StoreError::Invalid("arquivo cifrado"))?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|_| StoreError::Invalid("arquivo cifrado"))?;
    Ok(key)
}

fn random(buf: &mut [u8]) -> Result<()> {
    getrandom::fill(buf).map_err(|_| StoreError::Invalid("gerador aleatório do sistema"))
}

/// Tipo de arquivo cifrado: assinatura, tamanho máximo e a mensagem para "não é este tipo".
struct FileKind {
    magic: &'static [u8],
    /// Assinatura antiga ainda aceita na importação (arquivos exportados pelo NetPilot).
    legacy_magic: &'static [u8],
    max_len: usize,
    not_ours: &'static str,
}

const CREDENTIALS_FILE: FileKind = FileKind {
    magic: MAGIC,
    legacy_magic: LEGACY_MAGIC,
    max_len: MAX_CREDENTIALS_FILE,
    not_ours: "arquivo (não é um arquivo de credenciais do Rumvex)",
};

/// O CSV cabe em [`MAX_IMPORT_BYTES`]; o arquivo cifrado soma o cabeçalho e a etiqueta (16).
pub const MAX_SESSIONS_FILE: usize = MAX_IMPORT_BYTES + HEADER_LEN + 16;

const SESSIONS_FILE: FileKind = FileKind {
    magic: SESSIONS_MAGIC,
    legacy_magic: LEGACY_SESSIONS_MAGIC,
    max_len: MAX_SESSIONS_FILE,
    not_ours: "arquivo (não é um arquivo de sessões do Rumvex)",
};

/// Cifra `plain` com a senha do arquivo (arquivo de credenciais).
fn seal(plain: &[u8], password: &str) -> Result<Vec<u8>> {
    seal_as(&CREDENTIALS_FILE, plain, password)
}

/// Decifra um arquivo de credenciais.
fn open(data: &[u8], password: &str) -> Result<Zeroizing<Vec<u8>>> {
    open_as(&CREDENTIALS_FILE, data, password)
}

/// Cifra `plain` com a senha do arquivo, com a assinatura de `kind`.
fn seal_as(kind: &FileKind, plain: &[u8], password: &str) -> Result<Vec<u8>> {
    check_file_password(password)?;
    let mut salt = [0u8; SALT_LEN];
    let mut nonce = [0u8; NONCE_LEN];
    random(&mut salt)?;
    random(&mut nonce)?;

    let mut out = Vec::with_capacity(HEADER_LEN + plain.len() + 16);
    out.extend_from_slice(kind.magic);
    out.push(VERSION);
    out.extend_from_slice(&M_COST.to_le_bytes());
    out.extend_from_slice(&T_COST.to_le_bytes());
    out.extend_from_slice(&P_COST.to_le_bytes());
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);

    let key = derive_key(password, &salt, M_COST, T_COST, P_COST)?;
    let cipher = Aes256Gcm::new_from_slice(key.as_ref())
        .map_err(|_| StoreError::Invalid("chave do arquivo"))?;
    let nonce = Nonce::<Aes256Gcm>::try_from(&nonce[..])
        .map_err(|_| StoreError::Invalid("arquivo cifrado"))?;
    let sealed = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plain,
                aad: &out,
            },
        )
        .map_err(|_| StoreError::Invalid("arquivo cifrado"))?;
    out.extend_from_slice(&sealed);
    Ok(out)
}

fn u32_at(data: &[u8], at: usize) -> u32 {
    let mut bytes = [0u8; 4];
    bytes.copy_from_slice(&data[at..at + 4]);
    u32::from_le_bytes(bytes)
}

/// Decifra. Senha errada e arquivo alterado dão o mesmo erro (não dá para saber qual).
fn open_as(kind: &FileKind, data: &[u8], password: &str) -> Result<Zeroizing<Vec<u8>>> {
    // Sem o mínimo de 12 (não trava arquivos antigos), mas sem senha gigante no Argon2.
    if password.chars().count() > MAX_FILE_PASSWORD {
        return Err(StoreError::Invalid(
            "senha do arquivo (ou arquivo alterado)",
        ));
    }
    let not_ours = StoreError::Invalid(kind.not_ours);
    if data.len() > kind.max_len {
        return Err(not_ours);
    }
    // Aceita o cabeçalho atual e o legado (NetPilot), cujo MAGIC é mais longo; o resto é idêntico.
    let magic_len = if data.starts_with(kind.magic) {
        kind.magic.len()
    } else if data.starts_with(kind.legacy_magic) {
        kind.legacy_magic.len()
    } else {
        return Err(not_ours);
    };
    let header_len = magic_len + 1 + 12 + SALT_LEN + NONCE_LEN;
    if data.len() < header_len + 16 {
        return Err(not_ours);
    }
    if data[magic_len] != VERSION {
        return Err(StoreError::Invalid(
            "arquivo (feito por uma versão mais nova do Rumvex)",
        ));
    }
    let at = magic_len + 1;
    let (m_cost, t_cost, p_cost) = (u32_at(data, at), u32_at(data, at + 4), u32_at(data, at + 8));
    if m_cost > MAX_M_COST || t_cost > MAX_T_COST || p_cost > MAX_P_COST {
        return Err(not_ours);
    }
    let salt = &data[at + 12..at + 12 + SALT_LEN];
    let nonce = &data[at + 12 + SALT_LEN..header_len];
    let (header, sealed) = data.split_at(header_len);

    let key = derive_key(password, salt, m_cost, t_cost, p_cost)?;
    let cipher =
        Aes256Gcm::new_from_slice(key.as_ref()).map_err(|_| StoreError::Invalid("chave"))?;
    let nonce = Nonce::<Aes256Gcm>::try_from(nonce).map_err(|_| StoreError::Invalid("arquivo"))?;
    cipher
        .decrypt(
            &nonce,
            Payload {
                msg: sealed,
                aad: header,
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| StoreError::Invalid("senha do arquivo (ou arquivo alterado)"))
}

impl Store {
    /// Gera o arquivo de sessões cifrado: o CSV de [`Store::export_hosts`] (sem usuário, senha
    /// ou host key) protegido pela senha do arquivo. Devolve o arquivo e quantos hosts levou.
    pub fn export_hosts_sealed(&self, file_password: &str) -> Result<(Vec<u8>, usize)> {
        check_file_password(file_password)?;
        let (csv, hosts) = self.export_hosts()?;
        Ok((
            seal_as(&SESSIONS_FILE, csv.as_bytes(), file_password)?,
            hosts,
        ))
    }

    /// Abre um arquivo de sessões e devolve o CSV, que segue para a prévia e a importação de
    /// sempre. Senha errada e arquivo alterado dão o mesmo erro.
    pub fn open_hosts_file(data: &[u8], file_password: &str) -> Result<String> {
        let plain = open_as(&SESSIONS_FILE, data, file_password)?;
        String::from_utf8(plain.to_vec())
            .map_err(|_| StoreError::Invalid("conteúdo do arquivo de sessões"))
    }

    /// Gera o arquivo cifrado com as credenciais escolhidas, senhas incluídas.
    pub fn export_credentials(&self, ids: &[Id], file_password: &str) -> Result<Vec<u8>> {
        check_file_password(file_password)?;
        if ids.is_empty() || ids.len() > MAX_ENTRIES {
            return Err(StoreError::Invalid("escolha de credenciais"));
        }
        let mut ids = ids.to_vec();
        ids.sort_unstable();
        ids.dedup();
        let groups: std::collections::HashMap<Id, String> = self
            .credential_groups()?
            .into_iter()
            .map(|g| (g.id, g.name))
            .collect();
        let mut credentials = Vec::with_capacity(ids.len());
        let mut size = 64;
        for &id in &ids {
            let c = self.credential(id)?;
            // Iria sem a chave: chegaria no outro computador como um login vazio.
            if c.key_path.is_some() {
                return Err(StoreError::Conflict(
                    "login por chave SSH não pode ser exportado",
                ));
            }
            credentials.push(Entry {
                password: self.credential_password(id)?.map(|s| s.expose().to_owned()),
                enable: self.credential_enable(id)?.map(|s| s.expose().to_owned()),
                name: c.name,
                username: c.username,
                after_login: c.after_login,
                telnet: c.telnet,
                group: c.group_id.and_then(|g| groups.get(&g).cloned()),
            });
        }
        for c in &credentials {
            size += 128
                + c.name.len()
                + c.username.len()
                + c.after_login.as_ref().map_or(0, String::len)
                + c.group.as_ref().map_or(0, String::len)
                + c.password.as_ref().map_or(0, String::len)
                + c.enable.as_ref().map_or(0, String::len);
        }
        // Espaço de sobra (escape JSON pode multiplicar por 6): o Vec nunca realoca, e nenhuma
        // cópia das senhas fica para trás sem zerar.
        let mut plain = Zeroizing::new(Vec::with_capacity(size * 6));
        serde_json::to_writer(&mut *plain, &Bundle { credentials })
            .map_err(|_| StoreError::Invalid("credenciais"))?;
        seal(&plain, file_password)
    }

    /// Lê o arquivo e cria as credenciais que ainda não existem aqui (pelo nome). Nada é
    /// sobrescrito: credencial com o mesmo nome fica como está.
    pub fn import_credentials(&self, data: &[u8], file_password: &str) -> Result<CredentialImport> {
        let plain = open(data, file_password)?;
        let bundle: Bundle = serde_json::from_slice(&plain)
            .map_err(|_| StoreError::Invalid("conteúdo do arquivo de credenciais"))?;
        if bundle.credentials.len() > MAX_ENTRIES {
            return Err(StoreError::Invalid("arquivo com credenciais demais"));
        }
        let mut names: std::collections::HashSet<String> =
            self.credentials()?.into_iter().map(|c| c.name).collect();
        let mut report = CredentialImport::default();
        // Grupos que já existem aqui e os que esta importação criou (minúsculas).
        let existing_groups: std::collections::HashSet<String> = self
            .credential_groups()?
            .into_iter()
            .map(|g| g.name.to_lowercase())
            .collect();
        let mut new_groups: std::collections::HashSet<String> = Default::default();
        for (index, entry) in bundle.credentials.iter().enumerate() {
            let name = entry.name.trim();
            if names.contains(name) {
                // Igual a um nome já salvo aqui: já foi validado.
                report.existing.push(name.to_owned());
                continue;
            }
            // Grupo do arquivo: o daqui com o mesmo nome, ou um novo, criado junto com o login (login
            // recusado não deixa grupo). Nome inválido ou grupos novos demais = sem grupo.
            let group = entry
                .group
                .as_deref()
                .and_then(|g| group_name(g).ok())
                .filter(|g| {
                    let key = g.to_lowercase();
                    existing_groups.contains(&key)
                        || new_groups.contains(&key)
                        || (new_groups.len() < MAX_NEW_GROUPS
                            && existing_groups.len() + new_groups.len()
                                < usize::try_from(MAX_CREDENTIAL_GROUPS).unwrap_or(0))
                });
            // Tudo numa transação: liberação para o Telnet e comando (só leitura) já certos.
            match self.create_login_with(
                name,
                &entry.username,
                entry.password.as_deref(),
                entry.enable.as_deref(),
                entry.telnet,
                entry.after_login.as_deref(),
                group.as_deref().map_or(LoginGroup::None, LoginGroup::Named),
            ) {
                Ok(created) => {
                    if let Some(g) = group {
                        let key = g.to_lowercase();
                        if !existing_groups.contains(&key) {
                            new_groups.insert(key);
                        }
                    }
                    names.insert(created.name.clone());
                    report.created.push(created.name);
                }
                Err(StoreError::Secret) => return Err(StoreError::Secret),
                // Nome do arquivo sem validação: não vai para a tela.
                Err(_) => report.invalid.push(format!("nº {}", index + 1)),
            }
        }
        Ok(report)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn so_abre_com_a_senha_certa_e_sem_alteracao() {
        let sealed = seal(b"segredo", "senha-do-arquivo").unwrap();
        assert!(sealed.starts_with(MAGIC));
        assert!(!sealed.windows(7).any(|w| w == b"segredo"));
        assert_eq!(
            open(&sealed, "senha-do-arquivo").unwrap().as_slice(),
            b"segredo"
        );
        assert!(open(&sealed, "senha-errada!").is_err());

        let mut alterado = sealed.clone();
        let ultimo = alterado.len() - 1;
        alterado[ultimo] ^= 1;
        assert!(open(&alterado, "senha-do-arquivo").is_err());

        // Trocar parâmetro no cabeçalho (AAD) também invalida.
        let mut cabecalho = sealed.clone();
        cabecalho[MAGIC.len() + 5] ^= 1;
        assert!(open(&cabecalho, "senha-do-arquivo").is_err());
    }

    #[test]
    fn recusa_senha_curta_e_arquivo_estranho() {
        assert!(seal(b"x", "curta").is_err());
        assert!(open(b"qualquer coisa", "senha-do-arquivo").is_err());
        let mut caro = seal(b"x", "senha-do-arquivo").unwrap();
        // m_cost gigante: recusa antes de alocar.
        caro[MAGIC.len() + 1..MAGIC.len() + 5].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(open(&caro, "senha-do-arquivo").is_err());
    }

    #[test]
    fn importa_arquivo_do_netpilot_antigo() {
        // Simula um .npcred exportado pelo NetPilot: mesmo formato, só o MAGIC antigo (mais longo).
        let antigo = FileKind {
            magic: LEGACY_MAGIC,
            legacy_magic: b"",
            max_len: MAX_CREDENTIALS_FILE,
            not_ours: "x",
        };
        let sealed = seal_as(&antigo, b"{\"credentials\":[]}", "senha-do-arquivo").unwrap();
        assert!(sealed.starts_with(LEGACY_MAGIC));
        // O Rumvex atual importa esse arquivo legado.
        assert_eq!(
            open(&sealed, "senha-do-arquivo").unwrap().as_slice(),
            b"{\"credentials\":[]}"
        );
    }

    fn arquivo(entradas: &[(&str, &str, &str)]) -> Vec<u8> {
        let credentials = entradas
            .iter()
            .map(|(name, username, group)| Entry {
                name: (*name).to_owned(),
                username: (*username).to_owned(),
                password: Some("s".to_owned()),
                enable: None,
                after_login: None,
                telnet: false,
                group: Some((*group).to_owned()),
            })
            .collect();
        let plain = serde_json::to_vec(&Bundle { credentials }).unwrap();
        seal(&plain, "senha-do-arquivo").unwrap()
    }

    fn memoria() -> Store {
        Store::open_in_memory(Box::new(crate::MemorySecretStore::new())).unwrap()
    }

    #[test]
    fn arquivo_de_sessoes_cifrado_volta_igual_e_nao_vira_credencial() {
        let origem = memoria();
        origem
            .import_hosts(
                "pasta;nome;endereco;porta;protocolo\r\nLAB/UM;SW-LAB;192.0.2.7;23;telnet\r\n",
            )
            .unwrap();
        let (arquivo, hosts) = origem.export_hosts_sealed("senha-do-arquivo").unwrap();
        assert_eq!(hosts, 1);
        assert!(arquivo.starts_with(SESSIONS_MAGIC));
        assert!(
            !arquivo.windows(9).any(|w| w == b"192.0.2.7"),
            "IP não aparece aberto"
        );

        let csv = Store::open_hosts_file(&arquivo, "senha-do-arquivo").unwrap();
        let destino = memoria();
        assert_eq!(destino.import_hosts(&csv).unwrap().created, 1);
        assert_eq!(destino.hosts().unwrap()[0].address, "192.0.2.7");

        assert!(Store::open_hosts_file(&arquivo, "senha-errada!!").is_err());
        assert!(origem.export_hosts_sealed("curta").is_err());
        // Um tipo de arquivo nunca abre como o outro.
        assert!(
            destino
                .import_credentials(&arquivo, "senha-do-arquivo")
                .is_err()
        );
        let cred = seal(b"{}", "senha-do-arquivo").unwrap();
        assert!(Store::open_hosts_file(&cred, "senha-do-arquivo").is_err());
    }

    #[test]
    fn login_recusado_nao_deixa_grupo_e_nome_reservado_vira_sem_grupo() {
        let store = memoria();
        let dados = arquivo(&[
            ("Ruim", "com\u{7}controle", "Lixo"),
            ("Bom", "noc", "Sem grupo"),
            ("Outro", "noc", "OLT"),
        ]);
        let r = store
            .import_credentials(&dados, "senha-do-arquivo")
            .unwrap();
        assert_eq!(r.created, vec!["Bom", "Outro"]);
        assert_eq!(r.invalid.len(), 1);
        let grupos: Vec<_> = store
            .credential_groups()
            .unwrap()
            .into_iter()
            .map(|g| g.name)
            .collect();
        assert_eq!(
            grupos,
            vec!["OLT"],
            "nem o grupo do login recusado nem o reservado"
        );
        assert!(store.create_credential_group("sem GRUPO").is_err());
    }

    #[test]
    fn arquivo_nao_cria_grupos_demais() {
        let store = memoria();
        let nomes: Vec<(String, String)> = (0..150)
            .map(|i| (format!("L{i}"), format!("G{i}")))
            .collect();
        let entradas: Vec<(&str, &str, &str)> = nomes
            .iter()
            .map(|(n, g)| (n.as_str(), "noc", g.as_str()))
            .collect();
        let r = store
            .import_credentials(&arquivo(&entradas), "senha-do-arquivo")
            .unwrap();
        assert_eq!(r.created.len(), 150, "os logins entram, só sem grupo");
        assert_eq!(store.credential_groups().unwrap().len(), MAX_NEW_GROUPS);
    }
}

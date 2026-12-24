//! Importação de hosts por CSV (inventário exportado de um NMS, planilha etc.).
//!
//! - Colunas: `endereco` (obrigatória), `nome`, `pasta` (`UF/CIDADE`), `porta`, `protocolo`,
//!   `atalhos` (outras pastas onde o host aparece, separadas por `|`).
//!   Outras colunas são ignoradas, menos as de senha: arquivo com senha é recusado.
//! - Host que já existe (endereço + porta + protocolo) **não é alterado**; só ganha os atalhos
//!   que faltam.
//! - Linha com erro é pulada e informada; as demais entram numa transação só.
//! - A prévia roda a mesma importação e desfaz no fim: o que ela mostra é o que será gravado.

use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;

use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};

use crate::error::{Result, StoreError};
use crate::model::{DescriptionSource, Folder, Id, Protocol};
use crate::store::{MAX_DESCRIPTION, MAX_NAME, Store, normalize_address, now, text};

/// Tamanho máximo do arquivo (o inventário de 250 hosts tem ~16 KB).
pub const MAX_IMPORT_BYTES: usize = 1024 * 1024;
const MAX_ROWS: usize = 5000;
const MAX_DEPTH: usize = 10;
/// Atalhos por linha (e por host: `add_shortcut` usa o mesmo teto).
pub(crate) const MAX_SHORTCUTS: usize = 20;
/// Pastas novas e atalhos novos por importação: um arquivo forjado não enche a árvore.
const MAX_NEW_FOLDERS: usize = 2000;
const MAX_NEW_SHORTCUTS: usize = 10_000;
/// Início de texto que o Excel trataria como fórmula.
const FORMULA_START: [char; 4] = ['=', '+', '-', '@'];
/// Trechos de título que indicam coluna de senha. Melhor esforço: só olha o cabeçalho.
const SECRET_TITLES: &[&str] = &["senha", "passw", "passphrase", "pwd", "secret", "community"];

/// Linha pulada. `reason` é texto fixo: o conteúdo da linha não volta na mensagem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportIssue {
    /// Linha do arquivo, contando do 1 (cabeçalho).
    pub line: usize,
    pub reason: &'static str,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    /// Hosts novos.
    pub created: usize,
    /// Quantos dos novos são Telnet.
    pub telnet: usize,
    /// Já cadastrados: ficam como estão.
    pub existing: usize,
    pub folders_created: usize,
    /// Atalhos novos (em hosts novos ou já cadastrados).
    pub shortcuts: usize,
    pub issues: Vec<ImportIssue>,
}

impl Store {
    /// O que [`Store::import_hosts`] faria com este arquivo. Não grava nada.
    pub fn preview_import(&self, csv: &str) -> Result<ImportReport> {
        self.run_import(csv, false)
    }

    /// Importa os hosts do CSV. Erro no meio do caminho = nada é gravado.
    pub fn import_hosts(&self, csv: &str) -> Result<ImportReport> {
        self.run_import(csv, true)
    }

    /// Todos os hosts no formato que [`Store::import_hosts`] lê, e quantos são. **Sem**
    /// usuário, senha ou host key: quem importa faz o próprio login e confere as chaves.
    pub fn export_hosts(&self) -> Result<(String, usize)> {
        let folders: HashMap<Id, Folder> = self.folders()?.into_iter().map(|f| (f.id, f)).collect();
        let hosts = self.hosts()?;
        let mut shortcuts: HashMap<Id, Vec<String>> = HashMap::new();
        for link in self.shortcuts()? {
            shortcuts
                .entry(link.host_id)
                .or_default()
                // `|` separa os atalhos na coluna: no nome da pasta vira `-`.
                .push(folder_path(&folders, Some(link.folder_id))?.replace('|', "-"));
        }
        // Nunca gerar um arquivo que o próprio Rumvex recusaria ou leria diferente.
        if hosts.len() > MAX_ROWS {
            return Err(StoreError::Conflict(
                "sessões demais para exportar (máximo 5000)",
            ));
        }
        // BOM: o Excel abre como UTF-8.
        let mut csv = String::from("\u{FEFF}pasta;nome;endereco;porta;protocolo;atalhos\r\n");
        for host in &hosts {
            let fields = [
                csv_field(&folder_path(&folders, host.folder_id)?),
                csv_field(host.description.as_deref().unwrap_or("")),
                host.address.clone(),
                host.port.to_string(),
                host.protocol.as_str().to_owned(),
                csv_field(
                    &shortcuts
                        .get(&host.id)
                        .map(|paths| paths.join(" | "))
                        .unwrap_or_default(),
                ),
            ];
            csv.push_str(&fields.join(";"));
            csv.push_str("\r\n");
        }
        if csv.len() > MAX_IMPORT_BYTES {
            return Err(StoreError::Conflict(
                "sessões demais para exportar (máximo 1 MB)",
            ));
        }
        Ok((csv, hosts.len()))
    }

    fn run_import(&self, csv: &str, commit: bool) -> Result<ImportReport> {
        let (rows, mut report) = parse(csv)?;
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut folders = Folders::load(&tx)?;
        let created_at = now();
        for row in &rows {
            let saved: Option<(Id, Option<Id>)> = tx
                .query_row(
                    "SELECT id, folder_id FROM hosts WHERE address = ?1 AND port = ?2 AND protocol = ?3",
                    params![row.address, row.port, row.protocol],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((host_id, home)) = saved {
                report.existing += 1;
                report.shortcuts += folders.link(&tx, host_id, home, &row.shortcuts, created_at)?;
                continue;
            }
            let folder_id = folders.ensure(&tx, &row.folder, created_at)?;
            let source = row.name.as_ref().map(|_| DescriptionSource::Manual);
            tx.execute(
                "INSERT INTO hosts (address, port, protocol, folder_id, description, \
                 description_source, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    row.address,
                    row.port,
                    row.protocol,
                    folder_id,
                    row.name,
                    source,
                    created_at
                ],
            )?;
            let host_id = tx.last_insert_rowid();
            report.shortcuts +=
                folders.link(&tx, host_id, folder_id, &row.shortcuts, created_at)?;
            report.created += 1;
            if row.protocol == Protocol::Telnet {
                report.telnet += 1;
            }
        }
        report.folders_created = folders.created;
        if commit {
            tx.commit()?;
        } else {
            tx.rollback()?;
        }
        Ok(report)
    }
}

/// Caminho `AVÓ/MÃE/FILHA`. `/` no nome viraria outro nível, então sai como `-`.
fn folder_path(folders: &HashMap<Id, Folder>, id: Option<Id>) -> Result<String> {
    let mut parts = Vec::new();
    let mut next = id;
    // O teto também protege de um ciclo no banco.
    while let Some(folder) = next.and_then(|id| folders.get(&id)) {
        if parts.len() == MAX_DEPTH {
            return Err(StoreError::Conflict(
                "há pastas com mais de 10 níveis; reorganize antes de exportar",
            ));
        }
        parts.push(folder.name.replace('/', "-"));
        next = folder.parent_id;
    }
    parts.reverse();
    Ok(parts.join("/"))
}

/// Campo do CSV: aspas quando precisa e `'` na frente do que o Excel leria como fórmula.
fn csv_field(value: &str) -> String {
    let value = if value.starts_with(FORMULA_START) {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    if value.contains([';', '"', ',']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

/// Pastas existentes, por (pai, nome sem diferenciar maiúsculas).
struct Folders {
    ids: HashMap<(Option<Id>, String), Id>,
    created: usize,
    /// Atalhos criados nesta importação.
    links: usize,
}

impl Folders {
    fn load(tx: &Transaction<'_>) -> Result<Self> {
        let mut ids = HashMap::new();
        let mut stmt = tx.prepare("SELECT id, parent_id, name FROM folders ORDER BY id")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let name: String = row.get(2)?;
            // Nome repetido no mesmo lugar: vale a pasta mais antiga.
            ids.entry((row.get(1)?, name.to_lowercase()))
                .or_insert(row.get(0)?);
        }
        Ok(Self {
            ids,
            created: 0,
            links: 0,
        })
    }

    /// Id da pasta do caminho, criando o que faltar. Caminho vazio = raiz.
    fn ensure(&mut self, tx: &Transaction<'_>, path: &[String], now: i64) -> Result<Option<Id>> {
        let mut parent = None;
        for name in path {
            let key = (parent, name.to_lowercase());
            let id = match self.ids.get(&key) {
                Some(&id) => id,
                None => {
                    if self.created >= MAX_NEW_FOLDERS {
                        return Err(StoreError::Invalid(
                            "pastas novas demais no arquivo (máximo 2000)",
                        ));
                    }
                    tx.execute(
                        "INSERT INTO folders (name, parent_id, created_at) VALUES (?1, ?2, ?3)",
                        params![name, parent, now],
                    )?;
                    let id = tx.last_insert_rowid();
                    self.ids.insert(key, id);
                    self.created += 1;
                    id
                }
            };
            parent = Some(id);
        }
        Ok(parent)
    }

    /// Atalhos do host nas pastas dos caminhos, criando as pastas que faltarem. Ignora a pasta
    /// do próprio host e atalho que já existe. Devolve quantos foram criados.
    fn link(
        &mut self,
        tx: &Transaction<'_>,
        host_id: Id,
        home: Option<Id>,
        paths: &[Vec<String>],
        now: i64,
    ) -> Result<usize> {
        let mut created = 0;
        for path in paths {
            let Some(folder_id) = self.ensure(tx, path, now)? else {
                continue;
            };
            if Some(folder_id) == home {
                continue;
            }
            if self.links >= MAX_NEW_SHORTCUTS {
                return Err(StoreError::Invalid(
                    "atalhos novos demais no arquivo (máximo 10000)",
                ));
            }
            let added = tx.execute(
                "INSERT OR IGNORE INTO host_shortcuts (folder_id, host_id, created_at) \
                 VALUES (?1, ?2, ?3)",
                params![folder_id, host_id, now],
            )?;
            self.links += added;
            created += added;
        }
        Ok(created)
    }
}

/// Linha válida do arquivo.
#[derive(Debug, PartialEq, Eq)]
struct HostRow {
    folder: Vec<String>,
    name: Option<String>,
    address: String,
    port: u16,
    protocol: Protocol,
    /// Caminhos das pastas onde o host também aparece.
    shortcuts: Vec<Vec<String>>,
}

/// Posição de cada coluna no cabeçalho.
#[derive(Default)]
struct Columns {
    address: usize,
    name: Option<usize>,
    folder: Option<usize>,
    port: Option<usize>,
    protocol: Option<usize>,
    shortcuts: Option<usize>,
}

impl Columns {
    fn from_header(header: &[String]) -> Result<Self> {
        let mut columns = Self::default();
        let mut address = None;
        for (i, title) in header.iter().enumerate() {
            let title = title.trim().to_lowercase();
            if SECRET_TITLES.iter().any(|word| title.contains(word)) {
                return Err(StoreError::Invalid(
                    "o arquivo tem coluna de senha; apague a coluna e tente de novo",
                ));
            }
            let slot = match title.as_str() {
                "endereco" | "endereço" | "ip" => &mut address,
                "nome" => &mut columns.name,
                "pasta" => &mut columns.folder,
                "porta" => &mut columns.port,
                "protocolo" => &mut columns.protocol,
                "atalhos" | "atalho" => &mut columns.shortcuts,
                _ => continue,
            };
            if slot.replace(i).is_some() {
                return Err(StoreError::Invalid("coluna repetida no cabeçalho do CSV"));
            }
        }
        columns.address = address.ok_or(StoreError::Invalid(
            "o CSV precisa da coluna \"endereco\" no cabeçalho",
        ))?;
        Ok(columns)
    }
}

fn parse(csv: &str) -> Result<(Vec<HostRow>, ImportReport)> {
    if csv.len() > MAX_IMPORT_BYTES {
        return Err(StoreError::Invalid("arquivo grande demais (máximo 1 MB)"));
    }
    let mut records = records(csv)?.into_iter();
    let (_, header) = records.next().ok_or(StoreError::Invalid("CSV vazio"))?;
    let columns = Columns::from_header(&header)?;
    if records.len() > MAX_ROWS {
        return Err(StoreError::Invalid("linhas demais no CSV (máximo 5000)"));
    }

    let mut rows = Vec::new();
    let mut report = ImportReport::default();
    let mut seen = HashSet::new();
    for (line, fields) in records {
        let row = parse_row(&columns, &fields).and_then(|row| {
            if seen.insert((row.address.clone(), row.port, row.protocol.as_str())) {
                Ok(row)
            } else {
                Err("endereço repetido no arquivo")
            }
        });
        match row {
            Ok(row) => rows.push(row),
            Err(reason) => report.issues.push(ImportIssue { line, reason }),
        }
    }
    Ok((rows, report))
}

fn parse_row(columns: &Columns, fields: &[String]) -> std::result::Result<HostRow, &'static str> {
    let field = |index: Option<usize>| {
        index
            .and_then(|i| fields.get(i))
            .map_or("", |value| value.trim())
    };
    // `'=...` é a proteção da exportação contra fórmula de planilha.
    let label = |index| {
        let value = field(index);
        value
            .strip_prefix('\'')
            .filter(|rest| rest.starts_with(FORMULA_START))
            .unwrap_or(value)
    };
    let address = field(Some(columns.address));
    // `010.0.0.1` ou um IP que a planilha virou número: o sistema poderia ler como outro IP.
    let only_numbers = address.chars().all(|c| c.is_ascii_digit() || c == '.');
    if only_numbers && address.parse::<Ipv4Addr>().is_err() {
        return Err("endereço inválido");
    }
    let address = normalize_address(address).map_err(|_| "endereço inválido")?;
    let port = match field(columns.port) {
        "" => None,
        value => Some(
            value
                .parse::<u16>()
                .ok()
                .filter(|&port| port != 0)
                .ok_or("porta inválida")?,
        ),
    };
    let protocol = match field(columns.protocol).to_ascii_lowercase().as_str() {
        "telnet" => Protocol::Telnet,
        // Sem protocolo, a porta 23 diz que é Telnet.
        "" if port == Some(Protocol::Telnet.default_port()) => Protocol::Telnet,
        "" | "ssh" => Protocol::Ssh,
        _ => return Err("protocolo inválido (use ssh ou telnet)"),
    };
    let port = port.unwrap_or(protocol.default_port());
    let name = match label(columns.name) {
        "" => None,
        value => Some(text(value, MAX_DESCRIPTION, "nome").map_err(|_| "nome inválido")?),
    };
    let folder = folder_parts(label(columns.folder))?;
    let shortcuts = label(columns.shortcuts)
        .split('|')
        .filter(|path| !path.trim().is_empty())
        .map(|path| folder_parts(path.trim()))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if shortcuts.len() > MAX_SHORTCUTS {
        return Err("atalhos demais na linha (máximo 20)");
    }
    Ok(HostRow {
        folder,
        name,
        address,
        port,
        protocol,
        shortcuts,
    })
}

/// `UF/CIDADE` → `["UF", "CIDADE"]`. Vazio = raiz.
fn folder_parts(path: &str) -> std::result::Result<Vec<String>, &'static str> {
    if path.is_empty() {
        return Ok(Vec::new());
    }
    let parts = path
        .split('/')
        .map(|part| text(part, MAX_NAME, "pasta").map_err(|_| "pasta inválida"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if parts.len() > MAX_DEPTH {
        return Err("pasta com níveis demais (máximo 10)");
    }
    Ok(parts)
}

/// Lê o CSV (RFC 4180): `;` ou `,` conforme o cabeçalho, aspas duplas, BOM opcional. Devolve
/// cada registro com a linha em que começa; registros em branco são ignorados.
fn records(csv: &str) -> Result<Vec<(usize, Vec<String>)>> {
    let csv = csv.strip_prefix('\u{FEFF}').unwrap_or(csv);
    let header = csv.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let delimiter = if header.contains(';') { ';' } else { ',' };

    let mut records = Vec::new();
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut line = 1;
    let mut start = 1;
    let mut chars = csv.chars().peekable();
    let mut push = |fields: &mut Vec<String>, start: usize| {
        let record = std::mem::take(fields);
        if record.iter().any(|f: &String| !f.trim().is_empty()) {
            records.push((start, record));
        }
    };
    while let Some(c) = chars.next() {
        if c == '\n' {
            line += 1;
        }
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                _ => field.push(c),
            }
        } else if c == '"' && field.is_empty() {
            quoted = true;
        } else if c == delimiter {
            fields.push(std::mem::take(&mut field));
        } else if c == '\n' {
            fields.push(std::mem::take(&mut field));
            push(&mut fields, start);
            start = line;
        } else {
            // O `\r` do fim de linha do Windows sai no `trim` de cada campo.
            field.push(c);
        }
    }
    if quoted {
        return Err(StoreError::Invalid("CSV com aspas sem fechar"));
    }
    fields.push(field);
    push(&mut fields, start);
    Ok(records)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn le_aspas_delimitador_bom_e_numero_da_linha() {
        let r = records("\u{FEFF}a;b\r\n\r\n\"x;\"\"y\"\"\nz\";2\r\n3;4").unwrap();
        assert_eq!(r[0], (1, vec!["a".into(), "b\r".into()]));
        assert_eq!(r[1].0, 3);
        assert_eq!(r[1].1[0], "x;\"y\"\nz");
        assert_eq!(r[2], (5, vec!["3".into(), "4".into()]));
        assert_eq!(records("a,b\n1,2").unwrap()[1].1, ["1", "2"]);
        assert!(records("a;b\n\"1;2").is_err());
    }
}

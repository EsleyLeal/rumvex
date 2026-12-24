//! Migrações do SQLite, controladas por `PRAGMA user_version`.
//! Regra: migração publicada nunca muda; mudança nova = item novo no fim da lista.

use rusqlite::Connection;

use crate::error::{Result, StoreError};

const V1: &str = "
CREATE TABLE folders (
    id         INTEGER PRIMARY KEY,
    name       TEXT    NOT NULL,
    parent_id  INTEGER REFERENCES folders(id) ON DELETE RESTRICT,
    created_at INTEGER NOT NULL
);

-- `secret_ref`: chave aleatória (128 bits) do segredo no cofre. Não usar o id: id pode se
-- repetir e o cofre sobrevive ao banco, então uma credencial nova herdaria senha antiga.
CREATE TABLE credentials (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT    NOT NULL UNIQUE,
    username   TEXT    NOT NULL,
    secret_ref TEXT    NOT NULL UNIQUE DEFAULT (lower(hex(randomblob(16)))),
    created_at INTEGER NOT NULL
);

CREATE TABLE hosts (
    id                 INTEGER PRIMARY KEY,
    address            TEXT    NOT NULL,
    port               INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
    protocol           TEXT    NOT NULL CHECK (protocol IN ('ssh', 'telnet')),
    credential_id      INTEGER REFERENCES credentials(id) ON DELETE SET NULL,
    folder_id          INTEGER REFERENCES folders(id) ON DELETE RESTRICT,
    description        TEXT,
    description_source TEXT    CHECK (description_source IN ('manual', 'prompt')),
    last_used_at       INTEGER,
    created_at         INTEGER NOT NULL,
    UNIQUE (address, port, protocol)
);
CREATE INDEX hosts_credential ON hosts(credential_id);
CREATE INDEX hosts_folder ON hosts(folder_id);

-- Uma host key por endereço e porta: tipo ou fingerprint diferente = chave alterada.
CREATE TABLE known_hosts (
    address       TEXT    NOT NULL,
    port          INTEGER NOT NULL,
    key_type      TEXT    NOT NULL,
    fingerprint   TEXT    NOT NULL,
    first_seen_at INTEGER NOT NULL,
    PRIMARY KEY (address, port)
);
";

/// Fase 2, etapa 6: opção "algoritmos legados" (SHA-1, CBC, 3DES) por host, desligada.
const V2: &str = "
ALTER TABLE hosts ADD COLUMN legacy_algorithms INTEGER NOT NULL DEFAULT 0
    CHECK (legacy_algorithms IN (0, 1));
";

/// Identificação de equipamento de cliente:
/// - `previous_description`: nome anterior (o IP passou para outro equipamento);
/// - `detected_name`: último nome visto no prompt, para avisar só quando ele **mudar**.
const V3: &str = "
ALTER TABLE hosts ADD COLUMN previous_description TEXT;
ALTER TABLE hosts ADD COLUMN detected_name TEXT;
";

/// Credencial liberada para o Telnet (texto puro). Só por escolha do usuário: as criadas no login
/// SSH ficam de fora, para a senha corporativa não ir em texto puro por um clique errado.
const V4: &str = "
ALTER TABLE credentials ADD COLUMN telnet INTEGER NOT NULL DEFAULT 0 CHECK (telnet IN (0, 1));
";

/// Comando digitado depois de entrar no Telnet (ex.: `show run`). Não é segredo.
const V5: &str = "
ALTER TABLE credentials ADD COLUMN after_login TEXT
    CHECK (after_login IS NULL OR length(after_login) BETWEEN 1 AND 200);
";

/// Atalho: o mesmo host aparecendo em outra pasta (ex.: roteador de borda em `UF/CIDADE` e em
/// `TROUBLESHOOTING DESTINO`). Apagar a pasta ou o host apaga o atalho; o host nunca.
const V6: &str = "
CREATE TABLE host_shortcuts (
    folder_id  INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    host_id    INTEGER NOT NULL REFERENCES hosts(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (folder_id, host_id)
) WITHOUT ROWID;
CREATE INDEX host_shortcuts_host ON host_shortcuts(host_id);
";

/// Ordem escolhida pelo usuário (arrastar na árvore). `NULL` = depois dos ordenados, por nome.
const V7: &str = "
ALTER TABLE folders ADD COLUMN position INTEGER;
ALTER TABLE hosts ADD COLUMN position INTEGER;
ALTER TABLE host_shortcuts ADD COLUMN position INTEGER;
";

/// Grupos de credenciais (ex.: "OLT", "Cisco"): só organização. Apagar o grupo não apaga os
/// logins: eles ficam sem grupo.
const V8: &str = "
CREATE TABLE credential_groups (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT    NOT NULL UNIQUE COLLATE NOCASE,
    created_at INTEGER NOT NULL
);
ALTER TABLE credentials ADD COLUMN group_id INTEGER
    REFERENCES credential_groups(id) ON DELETE SET NULL;
CREATE INDEX credentials_group ON credentials(group_id);
";

/// Histórico de sessão (ADR-0006): só o índice. O texto fica em arquivos criptografados (`file` é
/// o nome deles, aleatório). Apagar o host apaga o índice; a varredura apaga os arquivos.
const V9: &str = "
ALTER TABLE hosts ADD COLUMN history INTEGER NOT NULL DEFAULT 0 CHECK (history IN (0, 1));
CREATE TABLE history_sessions (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    host_id    INTEGER NOT NULL REFERENCES hosts(id) ON DELETE CASCADE,
    file       TEXT    NOT NULL UNIQUE,
    started_at INTEGER NOT NULL,
    ended_at   INTEGER NOT NULL,
    bytes      INTEGER NOT NULL DEFAULT 0,
    state      TEXT    NOT NULL CHECK (state IN ('open', 'ended', 'interrupted'))
);
CREATE INDEX history_sessions_host ON history_sessions(host_id, started_at);
";

/// Login SSH por chave: só o caminho do arquivo. O conteúdo da chave nunca entra no banco, e a
/// senha dela fica no cofre, separada da senha de login.
const V10: &str = "
ALTER TABLE credentials ADD COLUMN key_path TEXT
    CHECK (key_path IS NULL OR length(key_path) BETWEEN 1 AND 1024);
";

const MIGRATIONS: &[&str] = &[V1, V2, V3, V4, V5, V6, V7, V8, V9, V10];

/// Versão de schema que este binário entende.
pub fn latest() -> i64 {
    MIGRATIONS.len() as i64
}

/// Aplica as migrações pendentes, cada uma na sua transação.
pub fn migrate(conn: &mut Connection) -> Result<()> {
    let current: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if current > latest() {
        return Err(StoreError::SchemaTooNew {
            found: current,
            supported: latest(),
        });
    }
    // Atualização do app que muda o banco: antes, uma cópia do banco como estava (dá para voltar
    // se a versão nova tiver problema). Sem cópia, não migra.
    if current > 0 && current < latest() {
        backup_before_migration(conn, current)?;
    }
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(current.max(0) as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", index as i64 + 1)?;
        tx.commit()?;
    }
    Ok(())
}

/// Copia o banco para `<banco>.backup-v<versão>` (ao lado dele) com `VACUUM INTO`: cópia
/// consistente, inclusive com WAL. Grava num `.tmp` e só renomeia depois de pronta: cópia pela
/// metade (disco cheio, app fechado) nunca fica com o nome final. Banco em memória não tem o que
/// copiar. Se a cópia dessa versão já existe (migração que falhou antes), fica a primeira.
fn backup_before_migration(conn: &Connection, version: i64) -> Result<()> {
    let Some(path) = conn.path().filter(|p| !p.is_empty()) else {
        return Ok(());
    };
    let target = format!("{path}.backup-v{version}");
    if std::path::Path::new(&target).exists() {
        return Ok(());
    }
    let partial = format!("{target}.tmp");
    let _ = std::fs::remove_file(&partial);
    conn.execute("VACUUM INTO ?1", [&partial])?;
    std::fs::rename(&partial, &target).map_err(|_| StoreError::BackupFailed)?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod backup_tests {
    use super::*;

    #[test]
    fn copia_o_banco_antes_de_migrar_e_so_uma_vez() {
        let dir = std::env::temp_dir().join(format!("rumvex-schema-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("rumvex.db");
        let backup = dir.join("rumvex.db.backup-v7");
        let partial = dir.join("rumvex.db.backup-v7.tmp");
        let _ = std::fs::remove_file(&db);
        let _ = std::fs::remove_file(&backup);
        // Sobra de uma cópia que não terminou: é descartada e refeita.
        std::fs::write(&partial, b"pela metade").unwrap();
        {
            // Banco como um app antigo deixou: só até a V7, com um host.
            let mut conn = Connection::open(&db).unwrap();
            for (index, sql) in MIGRATIONS.iter().take(7).enumerate() {
                let tx = conn.transaction().unwrap();
                tx.execute_batch(sql).unwrap();
                tx.pragma_update(None, "user_version", index as i64 + 1)
                    .unwrap();
                tx.commit().unwrap();
            }
            conn.execute(
                "INSERT INTO hosts (address, port, protocol, created_at) \
                 VALUES ('192.0.2.1', 22, 'ssh', 0)",
                [],
            )
            .unwrap();
            migrate(&mut conn).unwrap();
            let version: i64 = conn
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
            assert_eq!(version, latest());
        }
        // A cópia ficou na V7, com o host.
        let copy = Connection::open(&backup).unwrap();
        let version: i64 = copy
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, 7);
        let hosts: i64 = copy
            .query_row("SELECT COUNT(*) FROM hosts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(hosts, 1);
        assert!(!partial.exists());
        drop(copy);
        // Banco já na versão atual: não copia de novo.
        let mut conn = Connection::open(&db).unwrap();
        migrate(&mut conn).unwrap();
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

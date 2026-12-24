//! Estado gerenciado pelo Tauri além do `SessionManager`: o banco e o controle de recarga.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rumvex_core::session::{SessionId, SessionManager};
use rumvex_store::{KeyringSecretStore, Store};

use crate::commands::error::{CommandError, ErrorKind};

/// Sessões abertas por Telnet: só nelas o Rumvex digita um login salvo. Uma senha digitada
/// num shell local iria para o histórico, e no SSH o login é outro. Ids nunca se repetem;
/// os de sessões encerradas saem a cada abertura.
#[derive(Debug, Default)]
pub struct TelnetSessions(Mutex<HashSet<SessionId>>);

impl TelnetSessions {
    fn lock(&self) -> MutexGuard<'_, HashSet<SessionId>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn add(&self, id: SessionId, sessions: &SessionManager) {
        let mut ids = self.lock();
        ids.retain(|&old| sessions.is_open(old));
        ids.insert(id);
    }

    pub fn contains(&self, id: SessionId) -> bool {
        self.lock().contains(&id)
    }
}

/// Nome do arquivo do banco dentro da pasta local de dados do app.
pub const DB_FILE: &str = "rumvex.db";

/// Identificador do app de verdade (`tauri.conf.json`).
const APP_IDENTIFIER: &str = "dev.rumvex.app";

/// Serviço no cofre do Windows. Uma versão de teste (outro identificador) tem o seu: nunca lê nem
/// apaga as senhas do app de verdade.
pub fn secret_service(identifier: &str) -> &str {
    if identifier == APP_IDENTIFIER {
        KeyringSecretStore::SERVICE
    } else {
        identifier
    }
}

/// Pasta de dados. No Linux só o dono entra (`0700`): o padrão deixaria outros usuários da
/// máquina lerem hosts e nomes. No Windows a pasta do perfil já é só do usuário.
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(not(unix))]
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        // Pasta que já existia com permissão mais aberta.
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Migração única de marca: a versão anterior guardava o banco na pasta vizinha `dev.netpilot.app`
/// com o nome `netpilot.db`. Se o banco atual ainda não existe e o antigo existe, copia os arquivos
/// do banco (incluindo backups e `-wal`/`-shm`) para a pasta nova com o nome atual. Só **copia**
/// (nunca apaga o original) e **nunca falha** a inicialização: se algo der errado, o app apenas
/// começa com um banco novo e o original continua intacto na pasta antiga. Devolve `true` quando
/// migrou (para, em seguida, trazer também as senhas do cofre com [`migrate_legacy_secrets`]).
pub fn migrate_legacy_db(new_dir: &Path) -> bool {
    const OLD_IDENTIFIER: &str = "dev.netpilot.app";
    const OLD_DB: &str = "netpilot.db";
    // Já tem banco novo (migrado ou criado): não mexe.
    if new_dir.join(DB_FILE).exists() {
        return false;
    }
    let Some(old_dir) = new_dir.parent().map(|p| p.join(OLD_IDENTIFIER)) else {
        return false;
    };
    // Nada a migrar.
    if !old_dir.join(OLD_DB).exists() {
        return false;
    }
    if create_private_dir(new_dir).is_err() {
        return false;
    }
    // Copia netpilot.db e todo arquivo irmão (backups, -wal, -shm), trocando só o prefixo do nome.
    if let Ok(entries) = std::fs::read_dir(&old_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if let Some(rest) = name.strip_prefix(OLD_DB) {
                let _ = std::fs::copy(entry.path(), new_dir.join(format!("{DB_FILE}{rest}")));
            }
        }
    }
    true
}

/// Serviço do cofre do app anterior (quando se chamava NetPilot). As senhas dos logins ficaram
/// gravadas aqui; a migração do banco sozinha não as traz, porque senha nunca fica no banco.
const OLD_SECRET_SERVICE: &str = "netpilot";

/// Logo após migrar o banco, traz também as senhas do cofre antigo (`netpilot`) para o atual, para
/// os logins já virem prontos. Só no app de verdade (um build de teste nunca lê o cofre real).
/// Idempotente e silenciosa: nunca apaga o cofre antigo nem falha a inicialização.
pub fn migrate_legacy_secrets(store: &Store, service: &str) {
    if service != KeyringSecretStore::SERVICE {
        return;
    }
    let _ = store.migrate_secrets_from(&KeyringSecretStore::with_service(OLD_SECRET_SERVICE));
}

/// Banco de sessões salvas. Se não abrir, o app continua (o shell local não depende dele) e
/// os comandos que precisam do banco devolvem `storeUnavailable`.
pub struct StoreState(Result<Arc<Store>, ErrorKind>);

impl StoreState {
    /// Abre (ou cria) o banco em `dir`, com senhas no keyring do sistema, no serviço `service`.
    pub fn open(dir: &Path, service: &str) -> Self {
        let opened = create_private_dir(dir)
            .map_err(|_| ErrorKind::StoreUnavailable)
            .and_then(|()| {
                Store::open(
                    dir.join(DB_FILE),
                    Box::new(KeyringSecretStore::with_service(service)),
                )
                .map_err(|_| ErrorKind::StoreUnavailable)
            });
        Self(opened.map(Arc::new))
    }

    /// Sem banco (pasta de dados indisponível).
    pub fn unavailable() -> Self {
        Self(Err(ErrorKind::StoreUnavailable))
    }

    #[cfg(test)]
    pub fn with(store: Store) -> Self {
        Self(Ok(Arc::new(store)))
    }

    pub fn get(&self) -> Result<Arc<Store>, CommandError> {
        self.0.as_ref().map(Arc::clone).map_err(|&kind| {
            CommandError::new(
                kind,
                "banco de sessões salvas indisponível (o terminal local continua funcionando)",
            )
        })
    }

    pub fn is_available(&self) -> bool {
        self.0.is_ok()
    }
}

/// Roda trabalho bloqueante (SQLite, keyring) fora das threads do runtime async.
pub async fn blocking<T, F>(work: F) -> Result<T, CommandError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, CommandError> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| CommandError::internal())?
}

/// Máximo de conexões SSH em andamento ao mesmo tempo (bug de UI conectando em loop).
pub const MAX_CONNECTING: usize = 16;

/// Conta as conexões em andamento. O [`ConnectSlot`] devolve a vaga ao sair de escopo.
#[derive(Debug, Default)]
pub struct ConnectSlots(Arc<AtomicUsize>);

/// Vaga de uma conexão em andamento.
#[derive(Debug)]
pub struct ConnectSlot(Arc<AtomicUsize>);

impl ConnectSlots {
    pub fn try_acquire(&self) -> Result<ConnectSlot, CommandError> {
        self.0
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                (n < MAX_CONNECTING).then_some(n + 1)
            })
            .map(|_| ConnectSlot(Arc::clone(&self.0)))
            .map_err(|_| {
                CommandError::new(
                    ErrorKind::Busy,
                    "muitas conexões em andamento; aguarde alguma terminar",
                )
            })
    }
}

impl Drop for ConnectSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Quantas vezes a página de cada webview (re)carregou.
///
/// Uma conexão SSH leva segundos. Se a página recarregar no meio, a sessão abriria em nome da
/// webview sem ninguém do outro lado para vê-la ou fechá-la. Quem conecta anota a geração no
/// início e descarta a conexão se ela mudou.
#[derive(Debug, Default)]
pub struct PageGenerations(Mutex<HashMap<String, u64>>);

impl PageGenerations {
    pub fn current(&self, label: &str) -> u64 {
        self.lock().get(label).copied().unwrap_or(0)
    }

    /// A página dessa webview começou a (re)carregar.
    pub fn bump(&self, label: &str) {
        *self.lock().entry(label.to_owned()).or_insert(0) += 1;
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, u64>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use rumvex_store::MemorySecretStore;

    #[test]
    fn geracao_muda_so_para_a_webview_que_recarregou() {
        let g = PageGenerations::default();
        assert_eq!(g.current("main"), 0);
        g.bump("main");
        assert_eq!(g.current("main"), 1);
        assert_eq!(g.current("outra"), 0);
    }

    #[test]
    fn vagas_de_conexao_tem_teto_e_voltam_ao_soltar() {
        let slots = ConnectSlots::default();
        let vagas: Vec<_> = (0..MAX_CONNECTING)
            .map(|_| slots.try_acquire().unwrap())
            .collect();
        assert_eq!(slots.try_acquire().unwrap_err().kind, ErrorKind::Busy);
        drop(vagas);
        assert!(slots.try_acquire().is_ok());
    }

    #[test]
    fn versao_de_teste_nao_usa_o_cofre_do_app() {
        assert_eq!(secret_service("dev.rumvex.app"), "rumvex");
        assert_eq!(secret_service("dev.rumvex.x"), "dev.rumvex.x");
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], APP_IDENTIFIER);
    }

    #[test]
    fn sem_banco_devolve_erro_tipado() {
        let s = StoreState::unavailable();
        assert!(!s.is_available());
        assert_eq!(s.get().unwrap_err().kind, ErrorKind::StoreUnavailable);
    }

    #[test]
    fn com_banco_devolve_o_store() {
        let s =
            StoreState::with(Store::open_in_memory(Box::new(MemorySecretStore::new())).unwrap());
        assert!(s.get().is_ok());
    }

    #[test]
    fn blocking_devolve_o_resultado() {
        tauri::async_runtime::block_on(async {
            assert_eq!(blocking(|| Ok(2 + 2)).await.unwrap(), 4);
            let erro = blocking::<(), _>(|| Err(CommandError::invalid("x")))
                .await
                .unwrap_err();
            assert_eq!(erro.kind, ErrorKind::InvalidInput);
        });
    }
}

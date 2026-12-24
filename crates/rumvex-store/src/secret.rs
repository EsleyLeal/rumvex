//! Cofre de segredos. Senhas ficam **somente** aqui, nunca no SQLite.
//!
//! - [`KeyringSecretStore`]: cofre do sistema (Windows Credential Manager).
//! - [`MemorySecretStore`]: em memória, para testes.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use zeroize::Zeroizing;

use crate::error::{Result, StoreError};

/// Segredo em memória: zerado ao sair de escopo e **nunca** impresso (`Debug` mostra `***`).
/// Sem `Clone`, `Display` ou `Serialize` de propósito; o valor só sai por [`SecretString::expose`].
pub struct SecretString(Zeroizing<String>);

impl SecretString {
    pub fn new(value: String) -> Self {
        Self(Zeroizing::new(value))
    }

    /// Valor em texto puro. Usar só para entregar ao protocolo (autenticação).
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for SecretString {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretString(***)")
    }
}

/// Cofre de segredos indexado por chave (ex.: `credential:<secret_ref>`).
pub trait SecretStore: Send + Sync {
    fn set(&self, key: &str, secret: &str) -> Result<()>;
    /// `None` quando não há segredo salvo para a chave.
    fn get(&self, key: &str) -> Result<Option<SecretString>>;
    /// Idempotente: apagar o que não existe é `Ok`.
    fn delete(&self, key: &str) -> Result<()>;
}

/// Cofre do sistema operacional. No Windows a entrada aparece no Gerenciador de Credenciais
/// como `<chave>.<serviço>` (ex.: `credential:3f9a….rumvex`).
#[derive(Debug, Clone)]
pub struct KeyringSecretStore {
    service: String,
}

impl KeyringSecretStore {
    /// Serviço usado pelo app.
    pub const SERVICE: &str = "rumvex";

    pub fn new() -> Self {
        Self::with_service(Self::SERVICE)
    }

    /// Serviço próprio: usado nos testes para não misturar com as credenciais reais.
    pub fn with_service(service: &str) -> Self {
        Self {
            service: service.to_owned(),
        }
    }

    fn entry(&self, key: &str) -> Result<keyring::Entry> {
        keyring::Entry::new(&self.service, key).map_err(|_| StoreError::Secret)
    }
}

impl Default for KeyringSecretStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SecretStore for KeyringSecretStore {
    fn set(&self, key: &str, secret: &str) -> Result<()> {
        self.entry(key)?
            .set_password(secret)
            .map_err(|_| StoreError::Secret)
    }

    fn get(&self, key: &str) -> Result<Option<SecretString>> {
        match self.entry(key)?.get_password() {
            Ok(secret) => Ok(Some(SecretString::new(secret))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(StoreError::Secret),
        }
    }

    fn delete(&self, key: &str) -> Result<()> {
        match self.entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(StoreError::Secret),
        }
    }
}

/// Cofre em memória, só para testes. Os valores são apagados da memória ao sair.
#[derive(Default)]
pub struct MemorySecretStore {
    entries: Mutex<HashMap<String, Zeroizing<String>>>,
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Se não há nenhum segredo guardado (testes conferem limpeza).
    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Zeroizing<String>>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl std::fmt::Debug for MemorySecretStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemorySecretStore").finish_non_exhaustive()
    }
}

impl SecretStore for MemorySecretStore {
    fn set(&self, key: &str, secret: &str) -> Result<()> {
        self.lock()
            .insert(key.to_owned(), Zeroizing::new(secret.to_owned()));
        Ok(())
    }

    fn get(&self, key: &str) -> Result<Option<SecretString>> {
        Ok(self
            .lock()
            .get(key)
            .map(|secret| SecretString::new(secret.as_str().to_owned())))
    }

    fn delete(&self, key: &str) -> Result<()> {
        self.lock().remove(key);
        Ok(())
    }
}

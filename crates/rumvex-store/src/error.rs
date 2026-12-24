//! Erros da store. Nenhuma variante carrega segredo: erros do keyring viram [`StoreError::Secret`]
//! sem o erro original (o `keyring` pode embutir os bytes do segredo, ex.: `BadEncoding`).

use thiserror::Error;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("erro no banco de dados: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("cofre de senhas do sistema indisponível ou com falha")]
    Secret,
    #[error("registro não encontrado")]
    NotFound,
    #[error("{0}")]
    Conflict(&'static str),
    #[error("valor inválido: {0}")]
    Invalid(&'static str),
    #[error(
        "banco criado por uma versão mais nova do Rumvex (schema {found}, suportado até {supported})"
    )]
    SchemaTooNew { found: i64, supported: i64 },
    #[error("falha ao gravar ou ler o histórico de sessão")]
    HistoryFile,
    #[error("não foi possível guardar a cópia do banco antes de atualizá-lo")]
    BackupFailed,
}

pub type Result<T> = std::result::Result<T, StoreError>;

//! Erro devolvido ao front por todos os comandos: categoria + mensagem curta em pt-BR.
//!
//! Nunca leva detalhe interno (caminho, usuário do Windows, texto de biblioteca, SQL) nem
//! segredo. As mensagens vêm de textos fixos daqui ou dos `Display` do core/store, que também
//! são fixos.

use rumvex_core::session::SessionError;
use rumvex_core::transport::TransportError;
use rumvex_core::transport::ssh::SshConnectError;
use rumvex_core::transport::telnet::TelnetConnectError;
use rumvex_store::StoreError;
use serde::Serialize;

/// Categoria do erro, para a UI decidir o que fazer (ex.: `busy` → tentar de novo,
/// `authFailed` → pedir a senha de novo, `noCommonAlgorithm` → sugerir "algoritmos legados").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    // Sessão
    NotFound,
    Closed,
    Busy,
    TooLarge,
    Limit,
    InvalidSize,
    OpenFailed,
    Unsupported,
    Internal,
    // Entrada e dados salvos
    InvalidInput,
    Conflict,
    StoreUnavailable,
    SecretUnavailable,
    // SSH
    LoginRequired,
    Unreachable,
    Refused,
    Timeout,
    HostKeyChanged,
    HostKeyNotTrusted,
    NoCommonAlgorithm,
    AuthFailed,
    /// A senha **salva** foi recusada: a UI deve pedir a senha (nunca tentar a salva de novo).
    SavedPasswordRejected,
    InvalidKey,
    /// O equipamento não aceitou a chave privada para este usuário.
    KeyRejected,
    ChannelRefused,
    Protocol,
}

/// Erro devolvido ao front: categoria + mensagem curta, sem detalhes internos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    pub kind: ErrorKind,
    pub message: String,
}

impl CommandError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn internal() -> Self {
        Self::new(ErrorKind::Internal, "erro interno")
    }

    pub fn invalid(what: &str) -> Self {
        Self::new(ErrorKind::InvalidInput, format!("valor inválido: {what}"))
    }
}

impl From<TransportError> for CommandError {
    fn from(e: TransportError) -> Self {
        match e {
            TransportError::Closed => Self::new(ErrorKind::Closed, "sessão encerrada"),
            TransportError::Busy => Self::new(ErrorKind::Busy, "sessão ocupada, tente novamente"),
            TransportError::TooLarge { max } => Self::new(
                ErrorKind::TooLarge,
                format!("envio grande demais (máximo {max} bytes)"),
            ),
            // O detalhe pode ter caminho do sistema e nome do usuário: não vai para a UI.
            TransportError::Spawn(_) => {
                Self::new(ErrorKind::OpenFailed, "não foi possível abrir o shell")
            }
            TransportError::Unsupported => Self::new(
                ErrorKind::Unsupported,
                "shell não suportado nesta plataforma",
            ),
        }
    }
}

impl From<SessionError> for CommandError {
    fn from(e: SessionError) -> Self {
        match e {
            SessionError::NotFound => Self::new(ErrorKind::NotFound, "sessão não encontrada"),
            SessionError::Limit { max } => Self::new(
                ErrorKind::Limit,
                format!("limite de {max} sessões abertas atingido"),
            ),
            SessionError::NoRuntime => Self::internal(),
            SessionError::Transport(e) => e.into(),
        }
    }
}

impl From<StoreError> for CommandError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::NotFound => Self::new(ErrorKind::NotFound, "registro não encontrado"),
            // Textos fixos do store (ex.: "a pasta não está vazia").
            StoreError::Conflict(message) => Self::new(ErrorKind::Conflict, message),
            StoreError::Invalid(what) => Self::invalid(what),
            StoreError::Secret => Self::new(
                ErrorKind::SecretUnavailable,
                "cofre de senhas do sistema indisponível",
            ),
            // O texto do SQLite pode ter SQL e caminho: não vai para a UI.
            StoreError::Db(_) => Self::new(ErrorKind::Internal, "erro no banco de dados"),
            StoreError::HistoryFile => Self::new(
                ErrorKind::Internal,
                "não foi possível gravar ou ler o histórico",
            ),
            StoreError::SchemaTooNew { .. } => Self::new(
                ErrorKind::StoreUnavailable,
                "banco criado por uma versão mais nova do Rumvex",
            ),
            StoreError::BackupFailed => Self::new(
                ErrorKind::StoreUnavailable,
                "não foi possível guardar a cópia do banco antes de atualizá-lo",
            ),
        }
    }
}

impl From<TelnetConnectError> for CommandError {
    fn from(e: TelnetConnectError) -> Self {
        let kind = match e {
            TelnetConnectError::Unreachable => ErrorKind::Unreachable,
            TelnetConnectError::Refused => ErrorKind::Refused,
            TelnetConnectError::Timeout => ErrorKind::Timeout,
        };
        Self::new(kind, e.to_string())
    }
}

impl From<SshConnectError> for CommandError {
    fn from(e: SshConnectError) -> Self {
        // Os `Display` do core são fixos em pt-BR, sem texto do servidor nem segredo.
        let message = e.to_string();
        let kind = match e {
            SshConnectError::Unreachable => ErrorKind::Unreachable,
            SshConnectError::Refused => ErrorKind::Refused,
            SshConnectError::Timeout => ErrorKind::Timeout,
            SshConnectError::HostKeyChanged => ErrorKind::HostKeyChanged,
            SshConnectError::HostKeyNotTrusted => ErrorKind::HostKeyNotTrusted,
            SshConnectError::NoCommonAlgorithm { .. } => ErrorKind::NoCommonAlgorithm,
            SshConnectError::AuthFailed => ErrorKind::AuthFailed,
            SshConnectError::InvalidKey => ErrorKind::InvalidKey,
            SshConnectError::ChannelRefused => ErrorKind::ChannelRefused,
            SshConnectError::Protocol(_) => ErrorKind::Protocol,
        };
        Self::new(kind, message)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn erro_de_spawn_nao_vaza_detalhe() {
        let erro: CommandError =
            TransportError::Spawn(r"C:\Users\fulano\segredo: acesso negado".into()).into();
        assert_eq!(erro.kind, ErrorKind::OpenFailed);
        assert!(!erro.message.contains("fulano"));
    }

    #[test]
    fn erros_do_core_viram_categorias() {
        let casos: [(SessionError, ErrorKind); 5] = [
            (SessionError::NotFound, ErrorKind::NotFound),
            (SessionError::Limit { max: 64 }, ErrorKind::Limit),
            (SessionError::NoRuntime, ErrorKind::Internal),
            (TransportError::Busy.into(), ErrorKind::Busy),
            (TransportError::Closed.into(), ErrorKind::Closed),
        ];
        for (erro, esperado) in casos {
            assert_eq!(CommandError::from(erro).kind, esperado);
        }
    }

    #[test]
    fn erro_serializa_em_camel_case() {
        let json = serde_json::to_string(&CommandError::new(ErrorKind::NotFound, "x")).unwrap();
        assert_eq!(json, r#"{"kind":"notFound","message":"x"}"#);
        let json =
            serde_json::to_string(&CommandError::new(ErrorKind::HostKeyChanged, "x")).unwrap();
        assert!(json.contains(r#""kind":"hostKeyChanged""#));
    }

    #[test]
    fn erros_do_store_viram_categorias() {
        let casos = [
            (StoreError::NotFound, ErrorKind::NotFound),
            (
                StoreError::Conflict("a pasta não está vazia"),
                ErrorKind::Conflict,
            ),
            (StoreError::Invalid("endereço"), ErrorKind::InvalidInput),
            (StoreError::Secret, ErrorKind::SecretUnavailable),
            (
                StoreError::SchemaTooNew {
                    found: 9,
                    supported: 2,
                },
                ErrorKind::StoreUnavailable,
            ),
        ];
        for (erro, esperado) in casos {
            assert_eq!(CommandError::from(erro).kind, esperado);
        }
        assert_eq!(
            CommandError::from(StoreError::Conflict("a pasta não está vazia")).message,
            "a pasta não está vazia"
        );
    }

    #[test]
    fn erros_de_conexao_ssh_viram_categorias() {
        let casos = [
            (SshConnectError::Unreachable, ErrorKind::Unreachable),
            (SshConnectError::Refused, ErrorKind::Refused),
            (SshConnectError::Timeout, ErrorKind::Timeout),
            (SshConnectError::HostKeyChanged, ErrorKind::HostKeyChanged),
            (
                SshConnectError::HostKeyNotTrusted,
                ErrorKind::HostKeyNotTrusted,
            ),
            (
                SshConnectError::NoCommonAlgorithm { kind: "kex" },
                ErrorKind::NoCommonAlgorithm,
            ),
            (SshConnectError::AuthFailed, ErrorKind::AuthFailed),
            (SshConnectError::InvalidKey, ErrorKind::InvalidKey),
            (SshConnectError::ChannelRefused, ErrorKind::ChannelRefused),
            (
                SshConnectError::Protocol("erro na negociação SSH".into()),
                ErrorKind::Protocol,
            ),
        ];
        for (erro, esperado) in casos {
            let c = CommandError::from(erro);
            assert_eq!(c.kind, esperado);
            assert!(!c.message.is_empty());
        }
    }
}

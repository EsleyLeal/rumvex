//! Núcleo do Rumvex.
//!
//! Regra de arquitetura: este crate **não depende de `tauri`** nem da UI.
//! Sessões, a trait `Transport` e os protocolos: ver ADR-0002 e
//! `docs/architecture/overview.md`.

pub mod history;
pub mod mac;
pub mod prompt;
pub mod session;
pub mod transport;

/// Versão do núcleo, vinda do `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versao_segue_o_cargo_toml() {
        assert!(VERSION.starts_with("0.1.0"), "{VERSION}");
    }
}

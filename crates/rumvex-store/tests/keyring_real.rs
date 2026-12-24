//! Cofre real do sistema (Windows Credential Manager). Mexe no cofre do usuário, então só roda
//! quando pedido: `cargo test -p rumvex-store --test keyring_real -- --ignored`.
//! Usa o serviço `rumvex-teste` (separado do app) e apaga o que criou.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use rumvex_store::{KeyringSecretStore, SecretStore};

#[test]
#[ignore = "usa o cofre real do sistema"]
fn grava_le_e_apaga_no_cofre_do_sistema() {
    let cofre = KeyringSecretStore::with_service("rumvex-teste");
    let chave = format!("credential:teste-{}", std::process::id());
    let senha = "Teste-ç-ã-€-123";

    cofre.set(&chave, senha).unwrap();
    let lida = cofre.get(&chave).unwrap();
    // Apaga antes de verificar, para não deixar lixo se a verificação falhar.
    cofre.delete(&chave).unwrap();

    assert_eq!(lida.as_ref().map(|s| s.expose()), Some(senha));
    assert!(cofre.get(&chave).unwrap().is_none(), "não apagou");
    cofre.delete(&chave).unwrap(); // idempotente
}

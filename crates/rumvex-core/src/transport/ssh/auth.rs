//! Login SSH: senha (por `password` **ou** keyboard-interactive) ou chave privada.
//!
//! Primeiro pergunta ao servidor quais métodos ele aceita (`none`) e usa **um** método com a
//! senha: `password` se oferecido, senão keyboard-interactive (comum com TACACS/RADIUS).
//! Nunca tenta os dois com a mesma senha: senha errada conta uma falha só, o que evita
//! bloquear a conta compartilhada quando a senha salva fica velha.
//!
//! No keyboard-interactive a senha responde **uma única vez**, e só a um prompt sem eco
//! (ex.: `Password:`). Prompt com eco, vários prompts na mesma rodada (ex.: senha + OTP) ou um
//! segundo pedido de senha viram `AuthFailed`: o Rumvex não chuta respostas.

use std::sync::Arc;

use russh::MethodKind;
use russh::client::{AuthResult, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, decode_secret_key};

use super::{Client, HostKeyVerifier, SshAuth, SshConnectError, map_error};

/// Rodadas de keyboard-interactive aceitas (algumas começam ou terminam com rodada vazia).
const MAX_ROUNDS: usize = 4;

pub(super) async fn authenticate<V: HostKeyVerifier>(
    handle: &mut Handle<Client<V>>,
    user: &str,
    auth: &SshAuth,
    legacy: bool,
) -> Result<(), SshConnectError> {
    let methods = match handle.authenticate_none(user).await.map_err(map_error)? {
        AuthResult::Success => return Ok(()),
        AuthResult::Failure {
            remaining_methods, ..
        } => remaining_methods,
    };

    match auth {
        SshAuth::Password(password) => {
            if methods.contains(&MethodKind::Password) {
                let result = handle
                    .authenticate_password(user, password.as_str())
                    .await
                    .map_err(map_error)?;
                success(result)
            } else if methods.contains(&MethodKind::KeyboardInteractive) {
                keyboard_interactive(handle, user, password).await
            } else {
                Err(SshConnectError::AuthFailed)
            }
        }
        SshAuth::PrivateKey { key, passphrase } => {
            let key = decode_secret_key(key, passphrase.as_ref().map(|p| p.as_str()))
                .map_err(|_| SshConnectError::InvalidKey)?;
            let hash = rsa_hash(handle, legacy).await?;
            let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash);
            let result = handle
                .authenticate_publickey(user, key)
                .await
                .map_err(map_error)?;
            success(result)
        }
    }
}

/// Confere se a chave abre com essa senha, sem conectar. Pode ser pesado (KDF da chave): chamar
/// fora da thread assíncrona.
pub fn check_private_key(key: &str, passphrase: Option<&str>) -> Result<(), SshConnectError> {
    decode_secret_key(key, passphrase)
        .map(|_| ())
        .map_err(|_| SshConnectError::InvalidKey)
}

fn success(result: AuthResult) -> Result<(), SshConnectError> {
    match result {
        AuthResult::Success => Ok(()),
        AuthResult::Failure { .. } => Err(SshConnectError::AuthFailed),
    }
}

/// Hash da assinatura com chave RSA (ignorado para outros tipos). SHA-1 (`ssh-rsa`) só no
/// modo legado e só se o servidor disser que é o único que aceita. Servidor que não informa
/// (`server-sig-algs` ausente) recebe SHA-256: assim um MITM que apague essa extensão não
/// força SHA-1.
async fn rsa_hash<V: HostKeyVerifier>(
    handle: &Handle<Client<V>>,
    legacy: bool,
) -> Result<Option<HashAlg>, SshConnectError> {
    Ok(
        match handle.best_supported_rsa_hash().await.map_err(map_error)? {
            Some(Some(hash)) => Some(hash),
            Some(None) if legacy => None,
            Some(None) | None => Some(HashAlg::Sha256),
        },
    )
}

async fn keyboard_interactive<V: HostKeyVerifier>(
    handle: &mut Handle<Client<V>>,
    user: &str,
    password: &str,
) -> Result<(), SshConnectError> {
    let mut answered = false;
    let mut response = handle
        .authenticate_keyboard_interactive_start(user, None)
        .await
        .map_err(map_error)?;
    for _ in 0..MAX_ROUNDS {
        let answers = match response {
            KeyboardInteractiveAuthResponse::Success => return Ok(()),
            KeyboardInteractiveAuthResponse::Failure { .. } => {
                return Err(SshConnectError::AuthFailed);
            }
            KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => {
                match prompts.as_slice() {
                    [] => Vec::new(),
                    [prompt] if !prompt.echo && !answered => {
                        answered = true;
                        // Cópia entregue ao russh (ele exige `String`; não é zerada).
                        vec![password.to_owned()]
                    }
                    _ => return Err(SshConnectError::AuthFailed),
                }
            }
        };
        response = handle
            .authenticate_keyboard_interactive_respond(answers)
            .await
            .map_err(map_error)?;
    }
    Err(SshConnectError::AuthFailed)
}

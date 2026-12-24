//! Listas de algoritmos negociados com o servidor.
//!
//! **Padrão:** o conjunto seguro do `russh` (curve25519/ML-KEM, ChaCha20/AES-GCM/AES-CTR,
//! HMAC-SHA2), sem SHA-1.
//!
//! **Legado (opção por host, desligada por padrão):** acrescenta, no fim de cada lista, o que
//! equipamento antigo costuma exigir: DH group1/group14/gex com SHA-1, AES-CBC, 3DES-CBC,
//! HMAC-SHA1 e assinatura `ssh-rsa` (SHA-1). Ficam por último: se o equipamento aceitar algo
//! moderno, o moderno é escolhido.
//!
//! **Ordem das host keys é fixa** (Ed25519 → ECDSA → RSA). Assim um servidor com várias
//! chaves apresenta sempre a mesma, e o TOFU não acusa "chave mudou" por causa de ordem.
//! O tipo guardado é o da chave (`ssh-rsa`), não o da assinatura: ligar o modo legado não
//! muda o tipo registrado.

use std::borrow::Cow;

use russh::client::GexParams;
use russh::keys::{Algorithm, EcdsaCurve, HashAlg};
use russh::{Preferred, cipher, kex, mac};

/// Host keys aceitas, em ordem fixa de preferência.
const HOST_KEYS: &[Algorithm] = &[
    Algorithm::Ed25519,
    Algorithm::Ecdsa {
        curve: EcdsaCurve::NistP256,
    },
    Algorithm::Ecdsa {
        curve: EcdsaCurve::NistP384,
    },
    Algorithm::Ecdsa {
        curve: EcdsaCurve::NistP521,
    },
    Algorithm::Rsa {
        hash: Some(HashAlg::Sha512),
    },
    Algorithm::Rsa {
        hash: Some(HashAlg::Sha256),
    },
];

/// Assinatura RSA com SHA-1 (`ssh-rsa`), só no modo legado.
const LEGACY_HOST_KEYS: &[Algorithm] = &[Algorithm::Rsa { hash: None }];

const LEGACY_KEX: &[kex::Name] = &[kex::DH_G14_SHA1, kex::DH_GEX_SHA1, kex::DH_G1_SHA1];

const LEGACY_CIPHERS: &[cipher::Name] = &[
    cipher::AES_256_CBC,
    cipher::AES_192_CBC,
    cipher::AES_128_CBC,
    cipher::TRIPLE_DES_CBC,
];

const LEGACY_MACS: &[mac::Name] = &[mac::HMAC_SHA1_ETM, mac::HMAC_SHA1];

/// Pseudo-algoritmos de extensão que o russh coloca na lista de kex (`ext-info-c`,
/// `kex-strict-*`). Ficam sempre depois dos algoritmos reais.
fn is_extension(name: &kex::Name) -> bool {
    [
        kex::EXTENSION_SUPPORT_AS_CLIENT,
        kex::EXTENSION_SUPPORT_AS_SERVER,
        kex::EXTENSION_OPENSSH_STRICT_KEX_AS_CLIENT,
        kex::EXTENSION_OPENSSH_STRICT_KEX_AS_SERVER,
    ]
    .contains(name)
}

/// Algoritmos oferecidos ao servidor.
pub(super) fn preferred(legacy: bool) -> Preferred {
    let base = Preferred::DEFAULT;
    if !legacy {
        return Preferred {
            key: Cow::Borrowed(HOST_KEYS),
            ..base
        };
    }

    let (ext, real): (Vec<kex::Name>, Vec<kex::Name>) =
        base.kex.iter().copied().partition(is_extension);
    let kex: Vec<kex::Name> = real
        .into_iter()
        .chain(LEGACY_KEX.iter().copied())
        .chain(ext)
        .collect();

    Preferred {
        kex: Cow::Owned(kex),
        key: Cow::Owned([HOST_KEYS, LEGACY_HOST_KEYS].concat()),
        cipher: Cow::Owned([base.cipher.as_ref(), LEGACY_CIPHERS].concat()),
        mac: Cow::Owned([base.mac.as_ref(), LEGACY_MACS].concat()),
        ..base
    }
}

/// Tamanhos de grupo do DH group exchange. O russh exige mínimo de 2048 bits; o padrão
/// dele é 3072, que alguns equipamentos antigos não oferecem.
pub(super) fn gex(legacy: bool) -> GexParams {
    if legacy {
        GexParams::new(2048, 4096, 8192).unwrap_or_default()
    } else {
        GexParams::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names<T: AsRef<str>>(list: &[T]) -> Vec<&str> {
        list.iter().map(AsRef::as_ref).collect()
    }

    #[test]
    fn padrao_nao_oferece_sha1_nem_cbc() {
        let p = preferred(false);
        let kex = names(&p.kex);
        assert!(!kex.iter().any(|n| n.ends_with("sha1")), "{kex:?}");
        let ciphers = names(&p.cipher);
        assert!(!ciphers.iter().any(|n| n.ends_with("-cbc")), "{ciphers:?}");
        let macs = names(&p.mac);
        assert!(!macs.iter().any(|n| n.contains("sha1")), "{macs:?}");
        assert!(!p.key.contains(&Algorithm::Rsa { hash: None }));
    }

    #[test]
    fn legado_acrescenta_no_fim_e_mantem_extensoes_por_ultimo() {
        let p = preferred(true);
        let kex = names(&p.kex);
        let g1 = kex.iter().position(|n| *n == "diffie-hellman-group1-sha1");
        let curve = kex.iter().position(|n| *n == "curve25519-sha256");
        let ext = kex.iter().position(|n| *n == "ext-info-c");
        assert!(curve < g1 && g1 < ext, "{kex:?}");
        assert!(names(&p.cipher).contains(&"3des-cbc"));
        assert!(names(&p.cipher).contains(&"aes128-cbc"));
        assert!(names(&p.mac).contains(&"hmac-sha1"));
        assert_eq!(p.key.last(), Some(&Algorithm::Rsa { hash: None }));
        // Moderno continua primeiro.
        assert_eq!(
            names(&p.cipher).first(),
            names(&preferred(false).cipher).first()
        );
    }

    #[test]
    fn ordem_das_host_keys_e_fixa() {
        let p = preferred(false);
        assert_eq!(p.key.first(), Some(&Algorithm::Ed25519));
        assert_eq!(&preferred(true).key[..HOST_KEYS.len()], HOST_KEYS);
    }
}

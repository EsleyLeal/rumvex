//! Identificação de endereço MAC: fabricante (lista pública do IEEE, embutida) e tipo
//! (aleatório/local, multicast, VRRP, HSRP…). Funções puras, sem rede.
//!
//! A lista vem de `data/oui.tsv`, gerada por `scripts/gerar-oui.mjs` a partir do `oui.csv` do
//! IEEE. Os nomes já vêm limpos (sem controle/bidi), mas a UI os trata como texto não confiável.

use std::collections::HashMap;
use std::fmt;
use std::sync::OnceLock;

/// Lista de fabricantes (prefixo de 24 bits → nome).
const OUI_DATA: &str = include_str!("../data/oui.tsv");

/// Endereço MAC de 48 bits.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Mac([u8; 6]);

impl Mac {
    pub fn octets(&self) -> [u8; 6] {
        self.0
    }

    /// Prefixo do fabricante (OUI): os 3 primeiros bytes.
    fn oui(&self) -> u32 {
        u32::from_be_bytes([0, self.0[0], self.0[1], self.0[2]])
    }
}

/// Formato padrão: `aa:bb:cc:dd:ee:ff`.
impl fmt::Display for Mac {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d, e, g] = self.0;
        write!(f, "{a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{g:02x}")
    }
}

impl fmt::Debug for Mac {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Mac({self})")
    }
}

/// Interpreta um MAC nos formatos usados pelos fabricantes:
/// `aa:bb:cc:dd:ee:ff`, `aa-bb-cc-dd-ee-ff` (Windows), `aabb.ccdd.eeff` (Cisco),
/// `aabb-ccdd-eeff` (Huawei/H3C) e `aabbccddeeff`. Maiúsculas ou minúsculas.
pub fn parse_mac(text: &str) -> Option<Mac> {
    let text = text.trim();
    let groups: Vec<&str> = if text.len() == 12 {
        vec![text]
    } else {
        let sep = [':', '-', '.'].into_iter().find(|s| text.contains(*s))?;
        text.split(sep).collect()
    };
    // 6 grupos de 2 (`:`/`-`), 3 grupos de 4 (`.`/`-`) ou 1 grupo de 12.
    let valid_shape = match groups.len() {
        6 => groups.iter().all(|g| g.len() == 2) && !text.contains('.'),
        3 => groups.iter().all(|g| g.len() == 4) && !text.contains(':'),
        1 => groups[0].len() == 12,
        _ => false,
    };
    if !valid_shape {
        return None;
    }
    let hex: String = groups.concat();
    if hex.len() != 12 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut octets = [0u8; 6];
    for (i, octet) in octets.iter_mut().enumerate() {
        *octet = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(Mac(octets))
}

/// Tipo do endereço, pelos bits do primeiro byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacKind {
    /// Endereço de fabricante (bit "local" zerado).
    Universal,
    /// Administrado localmente: MAC aleatório (privacidade), VM, gerado por software.
    Local,
    Multicast,
    Broadcast,
}

/// O que se sabe de um MAC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacInfo {
    pub mac: Mac,
    pub kind: MacKind,
    /// Fabricante pela lista do IEEE (só faz sentido em `Universal`).
    pub vendor: Option<&'static str>,
    /// Explicação de endereços conhecidos (VRRP, HSRP, STP…), em pt-BR.
    pub note: Option<String>,
}

fn oui_table() -> &'static HashMap<u32, &'static str> {
    static TABLE: OnceLock<HashMap<u32, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| {
        OUI_DATA
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| {
                let (prefix, name) = line.split_once('\t')?;
                Some((u32::from_str_radix(prefix, 16).ok()?, name))
            })
            .collect()
    })
}

/// Endereços com significado conhecido, independentes de fabricante.
fn known_note(mac: &Mac) -> Option<String> {
    let o = mac.0;
    match o {
        [0xff, 0xff, 0xff, 0xff, 0xff, 0xff] => Some("broadcast (todos os equipamentos)".into()),
        [0x00, 0x00, 0x5e, 0x00, 0x01, g] => Some(format!("IP virtual VRRP (IPv4), grupo {g}")),
        [0x00, 0x00, 0x5e, 0x00, 0x02, g] => Some(format!("IP virtual VRRP (IPv6), grupo {g}")),
        [0x00, 0x00, 0x0c, 0x07, 0xac, g] => Some(format!("IP virtual HSRP v1, grupo {g}")),
        [0x00, 0x00, 0x0c, 0x9f, hi, lo] if hi & 0xf0 == 0xf0 => {
            let group = u16::from(hi & 0x0f) << 8 | u16::from(lo);
            Some(format!("IP virtual HSRP v2, grupo {group}"))
        }
        [0x00, 0x07, 0xb4, 0x00, g, f] => {
            Some(format!("IP virtual GLBP, grupo {g}, encaminhador {f}"))
        }
        [0x01, 0x80, 0xc2, 0x00, 0x00, 0x00] => Some("Spanning Tree (BPDU)".into()),
        [0x01, 0x80, 0xc2, 0x00, 0x00, 0x02] => Some("LACP / protocolos lentos (802.3)".into()),
        [0x01, 0x80, 0xc2, 0x00, 0x00, 0x0e] => Some("LLDP".into()),
        [0x01, 0x00, 0x0c, 0xcc, 0xcc, 0xcc] => Some("CDP / VTP / DTP (Cisco)".into()),
        [0x01, 0x00, 0x0c, 0xcc, 0xcc, 0xcd] => Some("PVST+ (Cisco)".into()),
        [0x01, 0x00, 0x5e, ..] => Some("multicast IPv4".into()),
        [0x33, 0x33, ..] => Some("multicast IPv6".into()),
        _ => None,
    }
}

/// Classifica o MAC e procura o fabricante.
pub fn describe(mac: Mac) -> MacInfo {
    let first = mac.0[0];
    let kind = if mac.0 == [0xff; 6] {
        MacKind::Broadcast
    } else if first & 0x01 != 0 {
        MacKind::Multicast
    } else if first & 0x02 != 0 {
        MacKind::Local
    } else {
        MacKind::Universal
    };
    // Endereço local/multicast não pertence a fabricante: o prefixo não diz nada.
    let vendor = match kind {
        MacKind::Universal => oui_table().get(&mac.oui()).copied(),
        _ => None,
    };
    let note = known_note(&mac).or_else(|| match kind {
        MacKind::Local => Some(
            "administrado localmente (ex.: MAC aleatório de celular/notebook, VM ou gerado por \
             software): não identifica fabricante"
                .into(),
        ),
        MacKind::Multicast => Some("endereço multicast".into()),
        _ => None,
    });
    MacInfo {
        mac,
        kind,
        vendor,
        note,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mac(text: &str) -> Mac {
        parse_mac(text).unwrap_or_else(|| panic!("deveria aceitar {text}"))
    }

    #[test]
    fn aceita_os_formatos_dos_fabricantes() {
        let esperado = Mac([0x28, 0x6f, 0xb9, 0x0a, 0xbc, 0xde]);
        for texto in [
            "28:6f:b9:0a:bc:de",
            "28:6F:B9:0A:BC:DE",
            "28-6f-b9-0a-bc-de",
            "286f.b90a.bcde",
            "286f-b90a-bcde",
            "286FB90ABCDE",
            " 286f.b90a.bcde ",
        ] {
            assert_eq!(mac(texto), esperado, "{texto}");
        }
        assert_eq!(esperado.to_string(), "28:6f:b9:0a:bc:de");
    }

    #[test]
    fn recusa_o_que_nao_e_mac() {
        for texto in [
            "",
            "28:6f:b9:0a:bc",
            "28:6f:b9:0a:bc:de:01",
            "28:6f:b9-0a:bc:de",
            "286f:b90a:bcde",
            "28.6f.b9.0a.bc.de",
            "286f.b90a.bcdg",
            "2001:db8::1",
            "192.168.10.1",
            "12:34:56",
            "286fb90abcd",
            "２８:6f:b9:0a:bc:de",
        ] {
            assert_eq!(parse_mac(texto), None, "{texto}");
        }
    }

    #[test]
    fn acha_o_fabricante_na_lista_embutida() {
        let info = describe(mac("0000.0c12.3456"));
        assert_eq!(info.kind, MacKind::Universal);
        assert_eq!(info.vendor, Some("Cisco Systems, Inc"));
        assert_eq!(info.note, None);
        assert!(oui_table().len() > 30_000);
    }

    #[test]
    fn mac_local_nao_tem_fabricante() {
        // Mesmo prefixo da Cisco com o bit "local" ligado (02:…): aleatório.
        let info = describe(mac("02:00:0c:12:34:56"));
        assert_eq!(info.kind, MacKind::Local);
        assert_eq!(info.vendor, None);
        assert!(info.note.is_some_and(|n| n.contains("aleatório")));
        assert_eq!(describe(mac("da:a1:19:00:00:01")).kind, MacKind::Local);
    }

    #[test]
    fn enderecos_virtuais_e_de_protocolo() {
        let casos = [
            ("0000.5e00.010a", "VRRP (IPv4), grupo 10"),
            ("00:00:5e:00:02:01", "VRRP (IPv6), grupo 1"),
            ("0000.0c07.ac1e", "HSRP v1, grupo 30"),
            ("0000.0c9f.f123", "HSRP v2, grupo 291"),
            ("0007.b400.0102", "GLBP, grupo 1, encaminhador 2"),
            ("0180.c200.0000", "Spanning Tree"),
            ("01:80:c2:00:00:0e", "LLDP"),
            ("0100.0ccc.cccc", "CDP"),
            ("01:00:5e:00:00:05", "multicast IPv4"),
            ("33:33:00:00:00:01", "multicast IPv6"),
            ("ffff.ffff.ffff", "broadcast"),
        ];
        for (texto, trecho) in casos {
            let note = describe(mac(texto)).note.unwrap_or_default();
            assert!(note.contains(trecho), "{texto}: {note}");
        }
        // VRRP/HSRP são unicast de fabricante: continuam com o nome do dono do prefixo.
        assert_eq!(
            describe(mac("0000.0c07.ac01")).vendor,
            Some("Cisco Systems, Inc")
        );
        assert_eq!(describe(mac("ffff.ffff.ffff")).kind, MacKind::Broadcast);
        assert_eq!(describe(mac("01:00:5e:00:00:05")).kind, MacKind::Multicast);
    }

    /// Mesma lista do `INVISIBLE` de `scripts/gerar-oui.mjs`.
    fn invisivel(c: char) -> bool {
        matches!(c,
            '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{ad}' | '\u{34f}' | '\u{61c}'
            | '\u{115f}' | '\u{1160}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e007f}')
    }

    #[test]
    fn lista_embutida_e_limpa_e_completa() {
        let linhas = OUI_DATA.lines().filter(|l| !l.starts_with('#')).count();
        // Nenhuma linha de dados descartada (formato quebrado ou prefixo repetido).
        assert_eq!(oui_table().len(), linhas);
        for (prefixo, nome) in oui_table() {
            assert!(*prefixo <= 0x00ff_ffff);
            assert!(
                !nome.is_empty() && nome.chars().count() <= 100,
                "{prefixo:06X}"
            );
            assert_eq!(nome.trim(), *nome, "{prefixo:06X}");
            assert!(!nome.chars().any(invisivel), "{prefixo:06X}: {nome:?}");
        }
    }

    #[test]
    fn prefixo_sem_dono_conhecido() {
        // 00:00:00 é da Xerox; um prefixo universal sem registro devolve `None`.
        let info = describe(mac("fc:ff:ff:00:00:01"));
        assert_eq!(info.kind, MacKind::Universal);
        assert_eq!(info.vendor, None);
    }
}

//! Nome e conteúdo do arquivo de backup da configuração de um equipamento. Só texto: quem grava
//! o arquivo é a casca do app, sempre dentro da pasta de backups.

use crate::error::{Result, StoreError};
use crate::model::Host;

/// Maior backup aceito (bytes).
pub const MAX_BACKUP_BYTES: usize = 32 * 1024 * 1024;
/// Tamanho máximo de cada parte do nome (endereço, descrição).
const MAX_PART: usize = 60;

/// Pasta do equipamento e nome do arquivo (sem extensão).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupName {
    /// Ex.: `192.0.2.1 - RT-01`.
    pub folder: String,
    /// Ex.: `192.0.2.1_RT-01_2026-12-18_1530`.
    pub stem: String,
}

/// Nomes do Windows que não podem ser arquivo nem pasta.
const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Parte segura de um nome de arquivo: letras, números, `.`, `-`, `_` e espaço. O resto (barras,
/// `:`, `..`, controle) vira `_`. Nunca vazio, nunca nome reservado, nunca termina em `.`/espaço.
fn part(value: &str) -> String {
    let mut out = String::new();
    for c in value.trim().chars().take(MAX_PART) {
        let ok = c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ' ' | '.');
        let c = if ok { c } else { '_' };
        // Sem `..` nem espaços/`_` repetidos.
        if (c == '.' && out.ends_with('.')) || (c == '_' && out.ends_with('_')) {
            continue;
        }
        out.push(c);
    }
    let out = out
        .trim_matches(|c: char| c == '.' || c == ' ' || c == '_')
        .to_owned();
    if out.is_empty() {
        return "equipamento".to_owned();
    }
    let upper = out.to_ascii_uppercase();
    let base = upper.split('.').next().unwrap_or("").trim_end();
    if RESERVED.contains(&base) {
        format!("_{out}")
    } else {
        out
    }
}

/// `2026-12-18_1530`: o único formato aceito para a data no nome.
fn check_taken_at(value: &str) -> Result<()> {
    let b = value.as_bytes();
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    let ok = b.len() == 15
        && digits(0..4)
        && b[4] == b'-'
        && digits(5..7)
        && b[7] == b'-'
        && digits(8..10)
        && b[10] == b'_'
        && digits(11..15);
    if ok {
        Ok(())
    } else {
        Err(StoreError::Invalid("data do backup"))
    }
}

/// Pasta e nome do backup do host: `IP - DESCRIÇÃO` e `IP_DESCRIÇÃO_data`.
pub fn backup_name(host: &Host, taken_at: &str) -> Result<BackupName> {
    check_taken_at(taken_at)?;
    let address = part(&host.address);
    let description = host
        .description
        .as_deref()
        .map(part)
        .filter(|d| d != "equipamento");
    Ok(match description {
        Some(d) => BackupName {
            folder: format!("{address} - {d}"),
            stem: format!("{address}_{d}_{taken_at}"),
        },
        None => BackupName {
            stem: format!("{address}_{taken_at}"),
            folder: address,
        },
    })
}

/// Formatação invisível (bidi, largura zero, BOM): esconderia ou inverteria texto no editor.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}' | '\u{FEFF}' | '\u{061C}' | '\u{00AD}'
    )
}

/// Conteúdo do arquivo: tamanho máximo e só texto (sem escape, controle nem formatação
/// invisível, a não ser quebra de linha e tabulação), para o arquivo abrir limpo em qualquer
/// editor.
pub fn backup_content(content: &str) -> Result<String> {
    if content.trim().is_empty() || content.len() > MAX_BACKUP_BYTES {
        return Err(StoreError::Invalid("conteúdo do backup"));
    }
    Ok(content
        .chars()
        .filter(|&c| (!c.is_control() || matches!(c, '\r' | '\n' | '\t')) && !is_invisible(c))
        .collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::model::Protocol;

    fn host(address: &str, description: Option<&str>) -> Host {
        Host {
            id: 1,
            address: address.to_owned(),
            port: 23,
            protocol: Protocol::Telnet,
            credential_id: None,
            folder_id: None,
            description: description.map(str::to_owned),
            description_source: None,
            last_used_at: None,
            created_at: 0,
            legacy_algorithms: false,
            previous_description: None,
            position: None,
        }
    }

    #[test]
    fn nome_com_ip_e_descricao() {
        let n = backup_name(&host("192.0.2.1", Some("RT-01")), "2026-12-18_1530").unwrap();
        assert_eq!(n.folder, "192.0.2.1 - RT-01");
        assert_eq!(n.stem, "192.0.2.1_RT-01_2026-12-18_1530");
        let n = backup_name(&host("192.0.2.1", None), "2026-12-18_1530").unwrap();
        assert_eq!(n.folder, "192.0.2.1");
        assert_eq!(n.stem, "192.0.2.1_2026-12-18_1530");
    }

    #[test]
    fn nome_nunca_sai_da_pasta_nem_usa_nome_reservado() {
        let n = backup_name(
            &host("2001:db8::1", Some("..\\..\\Windows/System32:x")),
            "2026-12-18_1530",
        )
        .unwrap();
        for nome in [&n.folder, &n.stem] {
            assert!(
                !nome.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']),
                "{nome}"
            );
            assert!(!nome.contains(".."), "{nome}");
        }
        assert_eq!(part("con"), "_con");
        assert_eq!(part("CON .x"), "_CON .x");
        assert_eq!(part("NUL.txt"), "_NUL.txt");
        assert_eq!(part("..."), "equipamento");
        assert_eq!(part("a\u{202e}b\u{7}"), "a_b");
        assert!(part(&"x".repeat(500)).len() <= MAX_PART);
    }

    #[test]
    fn data_so_no_formato_certo() {
        let h = host("192.0.2.1", None);
        for ruim in [
            "",
            "2026-12-18",
            "2026-12-18_15:30",
            "../../x_2026-1",
            "2026-12-18_1530x",
        ] {
            assert!(backup_name(&h, ruim).is_err(), "{ruim}");
        }
    }

    #[test]
    fn conteudo_so_texto_e_com_teto() {
        assert_eq!(
            backup_content("a\x1b[31mb\r\n\tc\u{0}").unwrap(),
            "a[31mb\r\n\tc"
        );
        assert_eq!(backup_content("a\u{202e}b\u{200b}c").unwrap(), "abc");
        assert!(backup_content("  ").is_err());
        assert!(backup_content(&"x".repeat(MAX_BACKUP_BYTES + 1)).is_err());
    }
}

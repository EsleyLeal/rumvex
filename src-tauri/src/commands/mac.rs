use rumvex_core::mac::{MacKind, describe, parse_mac};
use serde::Serialize;

use super::error::CommandError;

/// Maior texto aceito (o MAC mais longo tem 17 caracteres; folga para espaços).
const MAX_MAC_TEXT: usize = 32;

/// Espelha `MacKind` do core.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MacKindDto {
    Universal,
    Local,
    Multicast,
    Broadcast,
}

/// O que se sabe de um MAC (lista pública do IEEE embutida no core).
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MacInfoDto {
    /// Formato padrão `aa:bb:cc:dd:ee:ff`.
    pub mac: String,
    pub kind: MacKindDto,
    pub vendor: Option<&'static str>,
    pub note: Option<String>,
}

/// Fabricante e tipo de um MAC. Só consulta a lista local: nada sai do computador.
/// `async`: roda fora da thread principal (a 1ª consulta monta a tabela de ~40 mil itens).
#[tauri::command(async)]
pub fn mac_lookup(mac: String) -> Result<MacInfoDto, CommandError> {
    if mac.len() > MAX_MAC_TEXT {
        return Err(CommandError::invalid("MAC"));
    }
    let parsed = parse_mac(&mac).ok_or_else(|| CommandError::invalid("MAC"))?;
    let info = describe(parsed);
    Ok(MacInfoDto {
        mac: info.mac.to_string(),
        kind: match info.kind {
            MacKind::Universal => MacKindDto::Universal,
            MacKind::Local => MacKindDto::Local,
            MacKind::Multicast => MacKindDto::Multicast,
            MacKind::Broadcast => MacKindDto::Broadcast,
        },
        vendor: info.vendor,
        note: info.note,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::commands::error::ErrorKind;

    #[test]
    fn devolve_fabricante_no_formato_padrao() {
        let info = mac_lookup("0000.0C12.3456".into()).expect("MAC válido");
        assert_eq!(info.mac, "00:00:0c:12:34:56");
        assert_eq!(info.kind, MacKindDto::Universal);
        assert_eq!(info.vendor, Some("Cisco Systems, Inc"));
        let json = serde_json::to_string(&info).expect("serializa");
        assert!(json.contains(r#""kind":"universal""#), "{json}");
    }

    #[test]
    fn recusa_texto_invalido_ou_longo() {
        for texto in ["", "nao-e-mac", "00:00:0c:12:34", &"a".repeat(1000)] {
            let erro = mac_lookup(texto.to_string()).expect_err("deveria recusar");
            assert_eq!(erro.kind, ErrorKind::InvalidInput, "{texto}");
        }
    }
}

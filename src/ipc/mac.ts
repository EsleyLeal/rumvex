import { invoke } from "@tauri-apps/api/core";

/** Espelha `MacKindDto` de `src-tauri/src/commands/mac.rs`. */
export type MacKind = "universal" | "local" | "multicast" | "broadcast";

/** Espelha `MacInfoDto`. */
export interface MacInfo {
  /** Formato padrão `aa:bb:cc:dd:ee:ff`. */
  mac: string;
  kind: MacKind;
  /** Fabricante pela lista pública do IEEE (embutida no app). */
  vendor: string | null;
  /** Explicação de endereços conhecidos (VRRP, HSRP, STP, MAC aleatório…). */
  note: string | null;
}

/** Fabricante e tipo de um MAC. Consulta só a lista local: nada sai do computador. */
export function lookupMac(mac: string): Promise<MacInfo> {
  return invoke<MacInfo>("mac_lookup", { mac });
}

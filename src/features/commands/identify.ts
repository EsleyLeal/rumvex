import { VENDOR_LABELS, type LibraryVendor } from "./library";

/** Fabricante da aba. `sure: false` = o prompt serve para vários (`SW-01#`) e isto é um palpite. */
export interface Identified {
  vendor: LibraryVendor;
  sure: boolean;
  /** Escolha anterior do usuário para este equipamento (pode ser trocada na lista). */
  remembered?: boolean;
}

/** Prompts que só um fabricante usa: valem mais que qualquer texto na tela. */
const PROMPTS: readonly [LibraryVendor, RegExp][] = [
  ["intelbras-8820i", /^intelbras-olt>$/i],
  // Base BDCOM: o modo de configuração usa `_`, como `SW-01_config_g0/1#`.
  ["intelbras-22", /^[\w.-]+_config(?:_[\w./]+)?#$/],
  ["intelbras", /^INTELBRAS(?:\([\w-]+\))?[>#]$/],
  ["intelbras-g16", /^(?:GPON|G16)(?:\([\w/ -]+\))?[>#]$/],
  // Menus do Fiberhome: `Admin\gpononu#`; linha AN6000: `Admin(config-if-pon-1/1/15)#`.
  ["fiberhome", /^(?:[\w.-]+(?:\\\w+)+|[\w.-]+\(config-if-pon-[\d/]+\))#$/],
  ["huawei-olt", /\(config-if-gpon-[\d/]+\)#$/],
  ["mikrotik", /^\[[^[\]@\s]+@[^[\]]+\] ?[^\s>]*>$/],
  ["nokia-sros", /^\*?[A-D]:[\w.@-]+(?:>[\w.>-]+)?[#$]$/],
  ["edgeos", /^[\w.-]+@[\w.-]+:[~/][^\s$]*\$$/],
  ["juniper-junos", /^[\w.-]+@[\w.-]+[>#]$/],
];

/** Fortinet: `FW-01 #`. Também casaria com o Extreme (`SW.1 #`), que o destaque já reconheceu. */
const FORTINET = /^[A-Za-z][\w.-]*(?: \([\w.-]+\))? [#$]$/;

/** Como cada sistema se apresenta no aviso de entrada ou no `show version`. */
const BANNERS: readonly [LibraryVendor, RegExp][] = [
  ["cisco-iosxr", /Cisco IOS XR Software/i],
  ["cisco-ios", /Cisco IOS(?:-XE)? Software/i],
  ["huawei-olt", /\bMA5[68]\d\d\b|SmartAX/],
  ["huawei-vrp", /Huawei Versatile Routing Platform/i],
  ["datacom", /\bDmOS\b|\bDATACOM\b/],
  ["zte-olt", /\bZXA10\b|\bgpon-(?:olt|onu)_\d/],
  ["fiberhome", /\bFiberHome\b/i],
  ["intelbras-22", /\bVersion 2\.2\.0[A-Z] Build \d+|\bIntelbras\b.*\bSG 1002 MR L2\+/i],
  ["intelbras", /\bINTELBRAS\b/i],
  ["fortinet", /\bFortiGate\b|\bFortiOS\b/],
  ["nokia-sros", /\bTiMOS-/],
  ["extreme-exos", /\bExtremeXOS\b/],
  ["edgeos", /\bEdgeOS\b|\bVyOS\b/],
];

/**
 * Fabricante da aba, na ordem: prompt que só ele usa; aviso de entrada ou `show version` na tela;
 * palpite pelo formato do prompt. Dois fabricantes na tela (ex.: vizinhos do LLDP) não decidem.
 */
export function identifyVendor(
  highlight: string | null,
  line: string,
  screen: string,
): Identified | null {
  const text = line.trimEnd();
  const prompt = PROMPTS.find(([, pattern]) => pattern.test(text));
  // `INTELBRAS#` é o nome de fábrica de linhas com comandos diferentes: a versão na tela decide.
  if (prompt && prompt[0] !== "intelbras") return { vendor: prompt[0], sure: true };
  if (highlight === "cisco-iosxr" || highlight === "huawei-vrp" || highlight === "extreme-exos")
    return { vendor: highlight, sure: true };
  if (FORTINET.test(text)) return { vendor: "fortinet", sure: true };

  const all = BANNERS.filter(([, pattern]) => pattern.test(screen));
  // O modelo ou a versão 2.2.0 decide qual linha Intelbras é.
  const seen = all.some(([id]) => id === "intelbras-22")
    ? all.filter(([id]) => id !== "intelbras")
    : all;
  if (seen.length === 1 && seen[0]) return { vendor: seen[0][0], sure: seen[0][0] !== "intelbras" };
  if (prompt) return { vendor: prompt[0], sure: false };
  if (highlight === "edgeos") return { vendor: "edgeos", sure: true };
  // `NOME#` é do Cisco, mas também de Datacom, ZTE, Intelbras, Raisecom…
  return highlight === "cisco-ios" ? { vendor: "cisco-ios", sure: false } : null;
}

const key = (hostId: number) => `rumvex.commandVendor.${hostId}`;

/** Fabricante que o usuário escolheu para este equipamento salvo. */
export function rememberedVendor(hostId: number | null): LibraryVendor | null {
  if (hostId === null) return null;
  try {
    const saved = localStorage.getItem(key(hostId));
    return saved !== null && Object.hasOwn(VENDOR_LABELS, saved) ? (saved as LibraryVendor) : null;
  } catch {
    return null;
  }
}

export function rememberVendor(hostId: number | null, vendor: LibraryVendor): void {
  if (hostId === null) return;
  try {
    localStorage.setItem(key(hostId), vendor);
  } catch {
    // Sem armazenamento: só não lembra.
  }
}

/** Ao apagar o equipamento: o id pode ser reaproveitado por outro. */
export function forgetVendor(hostId: number): void {
  try {
    localStorage.removeItem(key(hostId));
  } catch {
    // Sem armazenamento: não havia o que esquecer.
  }
}

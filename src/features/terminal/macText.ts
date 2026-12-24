/** Um MAC encontrado numa linha do terminal. */
export interface MacMatch {
  /** Posição do primeiro caractere na linha (0 = início). */
  index: number;
  text: string;
}

const HEX2 = "[0-9A-Fa-f]{2}";
const HEX4 = "[0-9A-Fa-f]{4}";

/**
 * `aa:bb:cc:dd:ee:ff`, `aa-bb-…` (separador igual nos 5), `aabb.ccdd.eeff` (Cisco) e
 * `aabb-ccdd-eeff` (Huawei). Antes e depois não pode haver hex nem separador colado (evita
 * pegar pedaço de IPv6, hash ou número de série); ponto final de frase é permitido.
 */
const MAC_PATTERN = new RegExp(
  `(?<![0-9A-Fa-f:.-])` +
    `(?:${HEX2}([:-])${HEX2}\\1${HEX2}\\1${HEX2}\\1${HEX2}\\1${HEX2}` +
    `|${HEX4}([.-])${HEX4}\\2${HEX4})` +
    `(?![0-9A-Fa-f:-]|\\.[0-9A-Fa-f])`,
  "g",
);

/** Máximo de MACs por linha (linha gigante não trava o hover). */
const MAX_PER_LINE = 64;

export function findMacs(line: string): MacMatch[] {
  const found: MacMatch[] = [];
  for (const match of line.matchAll(MAC_PATTERN)) {
    found.push({ index: match.index, text: match[0] });
    if (found.length >= MAX_PER_LINE) break;
  }
  return found;
}

/** Os 12 dígitos em minúsculo, ou `null` se não for MAC. */
function hexOf(mac: string): string | null {
  const hex = mac.replace(/[:.-]/g, "").toLowerCase();
  return /^[0-9a-f]{12}$/.test(hex) ? hex : null;
}

export interface MacFormats {
  /** `aa:bb:cc:dd:ee:ff` */
  standard: string;
  /** `aabb.ccdd.eeff` */
  cisco: string;
  /** `aabb-ccdd-eeff` */
  huawei: string;
}

/** O mesmo MAC nos formatos usados para procurar em cada fabricante. */
export function macFormats(mac: string): MacFormats | null {
  const hex = hexOf(mac);
  if (!hex) return null;
  const pairs = hex.match(/../g) as string[];
  const quads = hex.match(/..../g) as string[];
  return { standard: pairs.join(":"), cisco: quads.join("."), huawei: quads.join("-") };
}

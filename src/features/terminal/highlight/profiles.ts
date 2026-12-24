import ciscoIos from "./rules/cisco-ios.json";
import ciscoIosxr from "./rules/cisco-iosxr.json";
import edgeos from "./rules/edgeos.json";
import extremeExos from "./rules/extreme-exos.json";
import global from "./rules/global.json";
import huaweiVrp from "./rules/huawei-vrp.json";

/**
 * Perfis de destaque por fabricante. As regras ficam em `rules/*.json` (dados, não código): para
 * ajustar uma cor ou palavra, mexa lá. As cores usam a paleta do tema do terminal.
 */
export type HighlightColor =
  | "red"
  | "green"
  | "yellow"
  | "blue"
  | "magenta"
  | "cyan"
  | "brightRed"
  | "brightGreen"
  | "brightYellow"
  | "brightBlue"
  | "brightMagenta"
  | "brightCyan";

export interface HighlightRule {
  name: string;
  regex: string;
  color: HighlightColor;
  /** Maior vence quando duas regras pegam o mesmo trecho. */
  priority: number;
  /** `palavra`: só o trecho; `linha`: a linha inteira (o regex casa a linha toda). */
  scope: "palavra" | "linha";
  /** Padrão: não diferencia maiúsculas. `false` para `Active`, `Idle`… exatos. */
  ignoreCase?: boolean;
}

export type VendorId = "cisco-ios" | "cisco-iosxr" | "edgeos" | "extreme-exos" | "huawei-vrp";
export type ProfileId = "global" | VendorId;

interface ProfileFile {
  profile: string;
  label: string;
  /** Prompt que identifica o fabricante (detecção automática). */
  detect?: string;
  /** Conteúdo que identifica o fabricante, quando o prompt não basta (EdgeOS parece Linux). */
  detectText?: string;
  rules: HighlightRule[];
}

const SGR: Record<HighlightColor, number> = {
  red: 31,
  green: 32,
  yellow: 33,
  blue: 34,
  magenta: 35,
  cyan: 36,
  brightRed: 91,
  brightGreen: 92,
  brightYellow: 93,
  brightBlue: 94,
  brightMagenta: 95,
  brightCyan: 96,
};

const FILES = [global, ciscoIos, ciscoIosxr, edgeos, extremeExos, huaweiVrp] as ProfileFile[];

/** Regras compiladas de um perfil: um regex só, com um grupo por regra, na ordem de prioridade. */
export interface CompiledProfile {
  id: ProfileId;
  label: string;
  pattern: RegExp;
  /** Cor de cada grupo `r0`, `r1`… */
  colors: number[];
}

function compile(id: ProfileId, label: string, rules: HighlightRule[]): CompiledProfile {
  const alternatives = rules.map((rule, index) => {
    const body = rule.ignoreCase === false ? rule.regex : `(?i:${rule.regex})`;
    return `(?<r${index}>${body})`;
  });
  return {
    id,
    label,
    pattern: new RegExp(alternatives.join("|"), "gm"),
    colors: rules.map((rule) => SGR[rule.color]),
  };
}

const byPriority = (a: HighlightRule, b: HighlightRule) => b.priority - a.priority;

function fileOf(id: ProfileId): ProfileFile {
  const file = FILES.find((f) => f.profile === id);
  if (!file) throw new Error(`perfil de destaque inexistente: ${id}`);
  return file;
}

const cache = new Map<ProfileId, CompiledProfile>();

/** Perfil pronto para uso: regras do fabricante primeiro (vencem), depois as globais. */
export function profile(id: ProfileId): CompiledProfile {
  let compiled = cache.get(id);
  if (!compiled) {
    const globalRules = [...fileOf("global").rules].sort(byPriority);
    const vendor = id === "global" ? [] : [...fileOf(id).rules].sort(byPriority);
    compiled = compile(id, fileOf(id).label, [...vendor, ...globalRules]);
    cache.set(id, compiled);
  }
  return compiled;
}

export const VENDORS: readonly { id: VendorId; label: string }[] = FILES.filter(
  (f) => f.profile !== "global",
).map((f) => ({ id: f.profile as VendorId, label: f.label }));

const DETECTORS: readonly { id: VendorId; pattern: RegExp }[] = FILES.filter(
  (f) => f.detect !== undefined,
)
  // O prompt do IOS é o mais genérico: fica por último.
  .sort((a, b) => Number(a.profile === "cisco-ios") - Number(b.profile === "cisco-ios"))
  .map((f) => ({ id: f.profile as VendorId, pattern: new RegExp(f.detect as string) }));

/** Fabricante pelo prompt (`RT-01#`, `<HUAWEI>`, `RP/0/RSP0/CPU0:RT#`, `* SW.1 #`). */
export function detectVendor(line: string): VendorId | null {
  const text = line.trimEnd();
  if (text.length === 0 || text.length > 200) return null;
  return DETECTORS.find((d) => d.pattern.test(text))?.id ?? null;
}

const TEXT_DETECTORS: readonly { id: VendorId; pattern: RegExp }[] = FILES.filter(
  (f) => f.detectText !== undefined,
).map((f) => ({ id: f.profile as VendorId, pattern: new RegExp(f.detectText as string, "m") }));

/** Fabricante pelo conteúdo (ex.: `interfaces {` do EdgeOS). `text` sem sequências de escape. */
export function detectVendorByText(text: string): VendorId | null {
  return TEXT_DETECTORS.find((d) => d.pattern.test(text))?.id ?? null;
}

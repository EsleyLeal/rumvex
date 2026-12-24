import {
  detectVendor,
  detectVendorByText,
  profile,
  type CompiledProfile,
  type ProfileId,
} from "./highlight/profiles";

/**
 * Destaque de cores na saída: pinta estados, endereços, interfaces, erros e palavras-chave em
 * equipamentos que não mandam cor (Cisco, Huawei, Extreme, Datacom…). As regras ficam em
 * `highlight/rules/*.json`, por fabricante.
 *
 * - Só na tela: o que o equipamento manda não muda, e copiar dá o texto original (o xterm copia
 *   o texto, sem as cores).
 * - Equipamento que já manda cor (MikroTik, Linux): a sessão inteira fica como ele mandou. Exceção:
 *   configuração reconhecida pelo conteúdo (EdgeOS), que vem sem cor mesmo quando o shell tem.
 * - Saída muito grande de uma vez passa sem destaque: a tela nunca trava por causa disto.
 */

const ESC = "\x1b";

/** Trecho de texto maior que isto (de uma vez) passa sem destaque. */
export const MAX_HIGHLIGHT_CHARS = 64 * 1024;
/** Linha incompleta maior que isto não espera o resto. */
const MAX_HOLD = 1024;
/** Pedaço pequeno sem quebra de linha é eco do que o usuário digita: aparece na hora. */
const ECHO_MAX = 4;

/** Linha maior que isto passa sem destaque: o custo dos regex fica limitado por linha. */
export const MAX_LINE_CHARS = 2048;

/** Pinta um trecho de texto puro (sem sequências de escape) com as regras do perfil, linha a linha. */
export function highlightText(text: string, rules: CompiledProfile = profile("global")): string {
  if (text.length === 0 || text.length > MAX_HIGHLIGHT_CHARS) return text;
  // Linhas com o separador junto: o texto volta idêntico, só com as cores.
  return text.replace(/[^\r\n]+/g, (line) =>
    line.length > MAX_LINE_CHARS ? line : highlightLine(line, rules),
  );
}

function highlightLine(line: string, { pattern, colors }: CompiledProfile): string {
  pattern.lastIndex = 0;
  return line.replace(pattern, (match: string, ...args: unknown[]) => {
    const groups = args[args.length - 1] as Record<string, string | undefined>;
    for (let i = 0; i < colors.length; i++) {
      if (groups[`r${i}`] !== undefined) {
        return match.length === 0 ? match : `${ESC}[${colors[i]}m${match}${ESC}[39m`;
      }
    }
    return match;
  });
}

/** Sequência de escape completa: CSI (`ESC[`), OSC (`ESC]`) ou as outras (`ESC c`, `ESC ( B`…). */
const ESCAPE = new RegExp(
  String.raw`\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[ -/]*[0-Z\\^-~])`,
  "g",
);

/** Cor mandada pelo equipamento: frente/fundo 30–38, 40–48, 90–97, 100–107. */
function hasNativeColor(text: string): boolean {
  // eslint-disable-next-line no-control-regex -- achar a sequência de cor é o objetivo
  for (const match of text.matchAll(/\x1b\[([0-9;]*)m/g)) {
    for (const param of (match[1] ?? "").split(";")) {
      const n = Number(param);
      if (
        param !== "" &&
        ((n >= 30 && n <= 38) || (n >= 40 && n <= 48) || (n >= 90 && n <= 97) || n >= 100)
      ) {
        return true;
      }
    }
  }
  return false;
}

/** Caractere que pode continuar uma palavra/endereço/interface no próximo pedaço. */
const WORD_CHAR = /[\w:./-]/;

/**
 * Destaque em fluxo. A saída chega em pedaços: a linha incompleta do fim espera o próximo pedaço
 * (ou o `flush`, que o terminal chama em ~25 ms), para as regras verem a linha inteira. O
 * fabricante é descoberto pelo prompt, a menos que tenha sido escolhido.
 */
export class Highlighter {
  private held = "";
  private native = false;
  /** Perfil escolhido pelo usuário: não muda com o prompt. */
  private readonly chosen: boolean;
  private rules: CompiledProfile;

  /** `profileId` fixo (escolhido pelo usuário) ou `null` = descobrir pelo prompt. */
  constructor(profileId: ProfileId | null = null) {
    this.chosen = profileId !== null;
    this.rules = profile(profileId ?? "global");
  }

  /** O equipamento já manda cor: tudo passa como veio. */
  get passthrough(): boolean {
    return this.native;
  }

  /** Perfil em uso. */
  get profileId(): ProfileId {
    return this.rules.id;
  }

  /** Tem texto esperando o próximo pedaço. */
  get pending(): boolean {
    return this.held.length > 0;
  }

  push(chunk: string): string {
    let text = this.held + chunk;
    this.held = "";
    if (!this.native && hasNativeColor(text)) this.native = true;
    if (this.native && detectVendorByText(plain(text))) this.native = false;
    if (this.native) return text;

    const lastEsc = text.lastIndexOf(ESC);
    const escEnd = lastEsc >= 0 ? escapeEndAt(text, lastEsc) : 0;
    if (escEnd < 0 && text.length - lastEsc <= MAX_HOLD) {
      // Sequência de escape cortada no fim: espera o resto.
      this.held = text.slice(lastEsc);
      text = text.slice(0, lastEsc);
    } else if (escEnd >= 0 && (chunk.length > ECHO_MAX || chunk.includes("\n"))) {
      const start = this.holdStart(text, escEnd);
      this.held = text.slice(start);
      text = text.slice(0, start);
    }
    return this.render(text);
  }

  /** Solta o que estava esperando (sem o próximo pedaço). */
  flush(): string {
    const text = this.held;
    this.held = "";
    return this.native ? text : this.render(text);
  }

  /** Onde começa o que espera: a linha incompleta do fim (ou só a última palavra, se for longa). */
  private holdStart(text: string, escEnd: number): number {
    const lineStart = Math.max(text.lastIndexOf("\n") + 1, escEnd);
    if (text.length - lineStart <= MAX_HOLD) return lineStart;
    let start = text.length;
    while (start > escEnd && text.length - start < 64 && WORD_CHAR.test(text[start - 1] ?? "")) {
      start--;
    }
    return text.length - start < 64 ? start : text.length;
  }

  private render(text: string): string {
    if (text.length === 0) return text;
    this.detect(text);
    if (text.length > MAX_HIGHLIGHT_CHARS) return text;
    let out = "";
    let last = 0;
    for (const match of text.matchAll(ESCAPE)) {
      out += highlightText(text.slice(last, match.index), this.rules) + match[0];
      last = match.index + match[0].length;
    }
    return out + highlightText(text.slice(last), this.rules);
  }

  /**
   * Procura o prompt do equipamento nas últimas linhas; achou, passa a usar as regras dele. Continua
   * olhando: de um roteador dá para entrar (telnet/ssh) num switch de outro fabricante.
   */
  private detect(text: string): void {
    if (this.chosen) return;
    // Só as últimas linhas: o prompt aparece no fim do que chegou.
    const clean = plain(text);
    const lines = clean.split(/\r?\n|\r/).slice(-4);
    for (const line of lines) {
      const vendor = detectVendor(line);
      if (vendor) {
        if (vendor !== this.rules.id) this.rules = profile(vendor);
        return;
      }
    }
    const byText = detectVendorByText(clean);
    if (byText && byText !== this.rules.id) this.rules = profile(byText);
  }
}

/** Texto sem sequências de escape e com quebra de linha simples (o `$` dos regex casa no `\n`). */
function plain(text: string): string {
  return text.replace(ESCAPE, "").replace(/(?<!\r)\r+\n/g, "\n");
}

/** Fim da sequência de escape que começa em `index`, ou -1 se ela está incompleta. */
function escapeEndAt(text: string, index: number): number {
  ESCAPE.lastIndex = index;
  const match = ESCAPE.exec(text);
  ESCAPE.lastIndex = 0;
  return match !== null && match.index === index ? index + match[0].length : -1;
}

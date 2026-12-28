/**
 * O texto manda Enter ao equipamento? Qualquer quebra de linha executa, mesmo numa linha só
 * (`reload` copiado com clique triplo vem com `\n` no fim): pede confirmação.
 */
export function pasteRunsCommand(text: string): boolean {
  return /[\r\n]/.test(text);
}

/** Linhas que viram comandos ao colar (cada quebra de linha é um Enter no equipamento). */
export function pasteLines(text: string): string[] {
  const lines = text.replace(/\r\n?/g, "\n").split("\n");
  if (lines.length > 1 && lines[lines.length - 1] === "") lines.pop();
  return lines;
}

const PREVIEW_LINES = 6;
const PREVIEW_WIDTH = 120;

/** Começo do texto para a confirmação: poucas linhas, curtas, sem caractere de controle. */
export function pastePreview(lines: string[]): string {
  const shown = lines.slice(0, PREVIEW_LINES).map((line) => {
    // Controle e invisíveis/direção do texto (bidi), que disfarçariam o comando na prévia.
    const clean = line.replace(
      // eslint-disable-next-line no-control-regex
      /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u200b-\u200f\u202a-\u202e\u2066-\u2069\ufeff]/g,
      "·",
    );
    return clean.length > PREVIEW_WIDTH ? `${clean.slice(0, PREVIEW_WIDTH)}…` : clean;
  });
  if (lines.length > PREVIEW_LINES) shown.push("…");
  return shown.join("\n");
}

// Controle (menos Tab e quebras de linha), invisíveis e direção do texto (bidi), tags e
// preenchimentos: a mesma lista do gerador do OUI, mais U+2028/2029 (a caixa mostra como
// quebra de linha, mas o equipamento não recebe Enter).
const HIDDEN =
  // eslint-disable-next-line no-control-regex, no-misleading-character-class
  /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f\u00ad\u034f\u061c\u115f\u1160\u180e\u200b-\u200f\u2028-\u202e\u2060-\u206f\u3164\ufe00-\ufe0f\ufeff\uffa0\ufff9-\ufffb\u{e0000}-\u{e007f}]/gu;

/** Quantos caracteres invisíveis ou de controle o texto tem (podem disfarçar um comando). */
export function hiddenChars(text: string): number {
  return text.match(HIDDEN)?.length ?? 0;
}

/**
 * Colar com o botão direito pede confirmação? Invisível ou controle sempre pede (ex.: ^O executa a
 * linha no bash sem quebra de linha); quebra de linha pede se a confirmação estiver ligada.
 */
export function rightClickPasteAsks(text: string, confirmEnabled: boolean): boolean {
  return hiddenChars(text) > 0 || (confirmEnabled && pasteRunsCommand(text));
}

/** O texto sem os caracteres invisíveis e de controle. */
export function stripHidden(text: string): string {
  return text.replace(HIDDEN, "");
}

/** Quantos Tab o texto tem: no CLI do equipamento o Tab completa o comando (`rel` + Tab). */
export function tabCount(text: string): number {
  return text.match(/\t/g)?.length ?? 0;
}

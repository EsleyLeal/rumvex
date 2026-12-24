import type { HistoryPage } from "../../ipc/history";

/** Uma linha do histórico. `at` = segundos desde 1970; `null` = aviso do próprio Rumvex. */
export interface TranscriptLine {
  at: number | null;
  text: string;
}

/** Linhas por bloco: o navegador só desenha os blocos que estão à vista. */
export const CHUNK_LINES = 200;
/** Resultados de busca marcados na tela. */
export const MAX_MATCHES = 1000;

export const GAP_NOTE = "[sessão muito grande: o meio não foi guardado]";
export const DAMAGED_NOTE = "[arquivo cortado ou alterado: o que vem depois não pôde ser lido]";

/** Linhas de uma parte (`<segundos>\t<texto>`), com os avisos de falta e de dano. */
export function parsePage(page: HistoryPage): TranscriptLine[] {
  const lines: TranscriptLine[] = page.gap ? [{ at: null, text: GAP_NOTE }] : [];
  for (const raw of page.text.split("\n")) {
    if (raw === "") continue;
    const tab = raw.indexOf("\t");
    const at = Number(raw.slice(0, tab));
    if (tab > 0 && Number.isFinite(at)) lines.push({ at, text: raw.slice(tab + 1) });
  }
  if (page.damaged) lines.push({ at: null, text: DAMAGED_NOTE });
  return lines;
}

const two = (n: number) => String(n).padStart(2, "0");

/** `[10:03:12] ` no horário do computador. */
export function clock(at: number): string {
  const date = new Date(at * 1000);
  return `[${two(date.getHours())}:${two(date.getMinutes())}:${two(date.getSeconds())}] `;
}

/** `22/12/2026 10:02 às 10:31` (com a data do fim se virou o dia). */
export function period(startedAt: number, endedAt: number): string {
  const day = (d: Date) => `${two(d.getDate())}/${two(d.getMonth() + 1)}/${d.getFullYear()}`;
  const hour = (d: Date) => `${two(d.getHours())}:${two(d.getMinutes())}`;
  const start = new Date(startedAt * 1000);
  const end = new Date(endedAt * 1000);
  const until = day(start) === day(end) ? hour(end) : `${day(end)} ${hour(end)}`;
  return `${day(start)} ${hour(start)} às ${until}`;
}

/** `45 s`, `29 min`, `2 h 5 min`. */
export function duration(startedAt: number, endedAt: number): string {
  const seconds = Math.max(0, endedAt - startedAt);
  if (seconds < 60) return `${seconds} s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes} min`;
  return `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
}

export function size(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${Math.round(kb)} KB`;
  return `${(kb / 1024).toFixed(1).replace(".", ",")} MB`;
}

export interface Match {
  line: number;
  start: number;
  end: number;
}

/** Texto puro (nunca expressão regular), sem diferenciar maiúsculas. */
export function findMatches(lines: TranscriptLine[], query: string): Match[] {
  const wanted = query.toLowerCase();
  const matches: Match[] = [];
  if (wanted === "") return matches;
  for (let line = 0; line < lines.length; line += 1) {
    const text = lines[line]?.text ?? "";
    const lower = text.toLowerCase();
    // Raro (ex.: "İ"): a minúscula tem outro tamanho e as posições não batem.
    const source = lower.length === text.length ? lower : text;
    let at = source.indexOf(wanted);
    while (at !== -1) {
      matches.push({ line, start: at, end: at + wanted.length });
      if (matches.length === MAX_MATCHES) return matches;
      at = source.indexOf(wanted, at + wanted.length);
    }
  }
  return matches;
}

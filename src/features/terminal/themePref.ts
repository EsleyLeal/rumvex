import { DEFAULT_THEME, themeById, type TerminalTheme, type ThemeId } from "./themes";
import { MAX_FONT, MIN_FONT } from "./zoom";

/** Tema escolhido, só deste computador. Trocar vale na hora para todas as abas. */
const KEY = "rumvex.theme";

let current: ThemeId = (() => {
  try {
    return themeById(localStorage.getItem(KEY) ?? DEFAULT_THEME).id;
  } catch {
    return DEFAULT_THEME;
  }
})();

/** Tamanho de fonte padrão escolhido pelo analista; ausente = o do tema. Só deste computador. */
const FONT_KEY = "rumvex.fontSize";

/** Tamanho salvo, se for um número inteiro dentro dos limites do zoom; senão, o do tema. */
export function parseFontSize(value: string | null): number | null {
  if (value === null || !/^\d{1,2}$/.test(value)) return null;
  const size = Number(value);
  return size >= MIN_FONT && size <= MAX_FONT ? size : null;
}

let fontSize: number | null = (() => {
  try {
    return parseFontSize(localStorage.getItem(FONT_KEY));
  } catch {
    return null;
  }
})();

const listeners = new Set<(theme: TerminalTheme) => void>();

/** Tema escolhido, com o tamanho de fonte do analista no lugar do do tema (se houver). */
export function currentTheme(): TerminalTheme {
  const theme = themeById(current);
  return fontSize === null ? theme : { ...theme, fontSize };
}

/** Tamanho de fonte padrão escolhido, ou `null` para usar o do tema. */
export function customFontSize(): number | null {
  return fontSize;
}

/** Troca o tamanho padrão (`null` = o do tema). Vale na hora para todas as abas, somado ao zoom. */
export function setFontSize(size: number | null): void {
  fontSize = size === null ? null : parseFontSize(String(size));
  try {
    if (fontSize === null) localStorage.removeItem(FONT_KEY);
    else localStorage.setItem(FONT_KEY, String(fontSize));
  } catch {
    // Sem armazenamento: vale só até fechar o app.
  }
  notify();
}

function notify(): void {
  const theme = currentTheme();
  for (const listener of listeners) listener(theme);
}

export function setTheme(id: ThemeId): void {
  current = themeById(id).id;
  try {
    localStorage.setItem(KEY, current);
  } catch {
    // Sem armazenamento: vale só até fechar o app.
  }
  notify();
}

/** Avisa quando o tema muda. Devolve a função que para de avisar. */
export function onThemeChange(listener: (theme: TerminalTheme) => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/**
 * Tema da interface (barras, botões, janelas). Não mexe no terminal nem nas cores de fabricante:
 * só troca as variáveis `--np-*` de App.css. Só deste computador.
 */
export const UI_THEMES = [
  { id: "classic", label: "Clássico" },
  { id: "rumvex", label: "Rumvex" },
] as const;

export type UiThemeId = (typeof UI_THEMES)[number]["id"];

/** Chave no localStorage (o main.tsx usa para acompanhar a troca feita em outra janela). */
export const UI_THEME_KEY = "rumvex.uiTheme";
/** Sem escolha salva: o tema da marca. Quem escolheu o Clássico continua nele. */
export const DEFAULT_UI_THEME: UiThemeId = "rumvex";

export function isUiTheme(value: unknown): value is UiThemeId {
  return UI_THEMES.some((theme) => theme.id === value);
}

export function readUiTheme(): UiThemeId {
  try {
    const saved = localStorage.getItem(UI_THEME_KEY);
    return isUiTheme(saved) ? saved : DEFAULT_UI_THEME;
  } catch {
    return DEFAULT_UI_THEME;
  }
}

/** Liga o tema na janela (o Clássico é o `:root` sem atributo). */
export function applyUiTheme(id: UiThemeId, root: HTMLElement = document.documentElement): void {
  if (id === "classic") delete root.dataset.uiTheme;
  else root.dataset.uiTheme = id;
}

export function setUiTheme(id: UiThemeId): void {
  applyUiTheme(id);
  try {
    localStorage.setItem(UI_THEME_KEY, id);
  } catch {
    // Sem armazenamento: vale só até fechar o app.
  }
}

import type { ITheme } from "@xterm/xterm";

/**
 * Temas do terminal como dados: trocar ou criar um tema é só mexer aqui. As cores do destaque
 * (up, down, interfaces…) usam a paleta do tema, então mudam junto.
 */
export interface TerminalTheme {
  id: ThemeId;
  /** Nome na tela. */
  label: string;
  background: string;
  /** Ausentes: as do xterm. */
  foreground?: string;
  cursor?: string;
  selection?: string;
  /** Fonte, em ordem de preferência (a primeira que existir vale). */
  fontFamily: string;
  /** Tamanho em pixels. */
  fontSize: number;
  fontWeight: number;
  fontWeightBold: number;
  /** Texto em negrito usa a versão brilhante da cor. */
  boldAsBright: boolean;
  /** Paleta ANSI: [normal, brilhante]. Ausente: a do xterm. */
  palette?: Record<AnsiColor, readonly [string, string]>;
}

export type AnsiColor =
  "black" | "red" | "green" | "yellow" | "blue" | "magenta" | "cyan" | "white";
export type ThemeId = "cockpit" | "classico";

/** Fonte embutida no app (ver `src/assets/fonts`); as outras são reserva. */
const UBUNTU_MONO = '"Ubuntu Mono", "Cascadia Mono", Consolas, "Courier New", monospace';

/**
 * Cockpit: fundo preto, texto claro e cores fortes para o que importa (estado, endereço,
 * interface, erro). Feito para leitura rápida de saída de equipamento num NOC.
 */
const COCKPIT: TerminalTheme = {
  id: "cockpit",
  label: "Cockpit",
  background: "#000000",
  foreground: "#ececec",
  cursor: "#b4b4c0",
  selection: "#3a4a5c",
  fontFamily: UBUNTU_MONO,
  // 8 pt na tela do Windows (96 dpi) = ~11 px.
  fontSize: 11,
  fontWeight: 500,
  fontWeightBold: 700,
  boldAsBright: true,
  palette: {
    black: ["#1d1d1d", "#7f7f7f"],
    red: ["#ff6060", "#ff8080"],
    green: ["#0eb06b", "#17ec92"],
    yellow: ["#bdbd12", "#dddb12"],
    blue: ["#1295bd", "#1ab9e8"],
    magenta: ["#fe4cfe", "#fe7cfe"],
    cyan: ["#53cbee", "#8ddcf3"],
    white: ["#cbcbcb", "#cbcbcb"],
  },
};

/** O visual de antes: fundo azulado, Cascadia 14 e as cores padrão do xterm. */
const CLASSICO: TerminalTheme = {
  id: "classico",
  label: "Clássico",
  background: "#111418",
  fontFamily: '"Cascadia Mono", Consolas, "Courier New", monospace',
  fontSize: 14,
  fontWeight: 400,
  fontWeightBold: 700,
  boldAsBright: true,
};

export const THEMES: readonly TerminalTheme[] = [COCKPIT, CLASSICO];
export const DEFAULT_THEME: ThemeId = "cockpit";

export function themeById(id: string | null | undefined): TerminalTheme {
  return THEMES.find((theme) => theme.id === id) ?? COCKPIT;
}

/** Converte para o formato do xterm.js. */
export function toXtermTheme(theme: TerminalTheme): ITheme {
  const xterm: Record<string, string | undefined> = {
    background: theme.background,
    foreground: theme.foreground,
    cursor: theme.cursor,
    cursorAccent: theme.cursor ? theme.background : undefined,
    selectionBackground: theme.selection,
  };
  const p = theme.palette;
  if (p) {
    for (const color of Object.keys(p) as AnsiColor[]) {
      const [normal, bright] = p[color];
      xterm[color] = normal;
      xterm[`bright${color[0]?.toUpperCase()}${color.slice(1)}`] = bright;
    }
  }
  // Campos ausentes ficam com o padrão do xterm.
  return Object.fromEntries(Object.entries(xterm).filter(([, v]) => v !== undefined)) as ITheme;
}

/** Opções do xterm que vêm do tema (cores, fonte, cursor). */
export function themeOptions(theme: TerminalTheme) {
  return {
    theme: toXtermTheme(theme),
    fontFamily: theme.fontFamily,
    fontSize: theme.fontSize,
    fontWeight: theme.fontWeight,
    fontWeightBold: theme.fontWeightBold,
    drawBoldTextInBrightColors: theme.boldAsBright,
    cursorStyle: "block" as const,
  };
}

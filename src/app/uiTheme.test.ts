import { describe, expect, it } from "vitest";

// @ts-expect-error -- sem @types/node no projeto; o vitest roda no Node (environment: "node").
import { readFileSync } from "node:fs";
import { applyUiTheme, DEFAULT_UI_THEME, isUiTheme, UI_THEMES } from "./uiTheme";

describe("uiTheme", () => {
  it("só aceita temas que existem", () => {
    expect(isUiTheme("rumvex")).toBe(true);
    expect(isUiTheme("classic")).toBe(true);
    expect(isUiTheme("rosa")).toBe(false);
    expect(isUiTheme(null)).toBe(false);
  });

  it("o padrão é o tema Rumvex", () => {
    expect(DEFAULT_UI_THEME).toBe("rumvex");
  });

  it("Clássico tira o atributo; os outros põem", () => {
    const root = { dataset: {} as DOMStringMap } as HTMLElement;
    applyUiTheme("rumvex", root);
    expect(root.dataset.uiTheme).toBe("rumvex");
    applyUiTheme("classic", root);
    expect(root.dataset.uiTheme).toBeUndefined();
  });
});

// Contraste lido do CSS de verdade: trocar uma cor do tema e deixar ilegível quebra o teste.
// (No vitest o `?raw` de CSS vem vazio: o CSS é desligado nos testes.)
const css = String(readFileSync(new URL("./App.css", import.meta.url), "utf8"));

function block(selector: string): Record<string, string> {
  const start = css.indexOf(`${selector} {`);
  if (start === -1) throw new Error(`bloco ${selector} não achado`);
  const body = css.slice(start, css.indexOf("}", start));
  const vars: Record<string, string> = {};
  for (const [, name, value] of body.matchAll(/(--np-[\w-]+):\s*([^;]+);/g)) {
    if (name && value) vars[name] = value.trim();
  }
  return vars;
}

const classic = block(":root");
const themes: Record<string, Record<string, string>> = {
  classic,
  rumvex: { ...classic, ...block(':root[data-ui-theme="rumvex"]') },
};

function resolve(vars: Record<string, string>, name: string): string {
  let value = vars[name] ?? "";
  for (let i = 0; i < 5 && value.startsWith("var("); i++) {
    value = vars[value.slice(4, -1)] ?? "";
  }
  return value;
}

function luminance(hex: string): number {
  const h = hex.replace("#", "");
  const full = h.length === 3 ? [...h].map((c) => c + c).join("") : h;
  const [r, g, b] = [0, 2, 4].map((i) => {
    const c = parseInt(full.slice(i, i + 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * (r ?? 0) + 0.7152 * (g ?? 0) + 0.0722 * (b ?? 0);
}

function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return ((hi ?? 0) + 0.05) / ((lo ?? 0) + 0.05);
}

/** Texto sobre fundo: 4,5 (WCAG AA). Marca/borda de foco: 3. */
const PAIRS: [string, string, number][] = [
  ["--np-text", "--np-bg", 4.5],
  ["--np-text", "--np-surface", 4.5],
  ["--np-text", "--np-sidebar", 4.5],
  ["--np-text", "--np-control", 4.5],
  ["--np-text", "--np-select", 4.5],
  ["--np-muted", "--np-bg", 4.5],
  ["--np-muted", "--np-surface", 4.5],
  ["--np-muted", "--np-sidebar", 4.5],
  ["--np-on-primary", "--np-accent", 4.5],
  ["--np-on-accent", "--np-accent", 4.5],
  ["--np-on-warning", "--np-warning", 4.5],
  ["--np-warning", "--np-bg", 4.5],
  ["--np-plaintext", "--np-bar", 4.5],
  ["--np-error", "--np-surface", 4.5],
  ["--np-accent-strong", "--np-bg", 3],
  ["--np-here", "--np-sidebar", 3],
];

describe.each(Object.keys(themes))("contraste do tema %s", (theme) => {
  const vars = themes[theme] ?? {};
  it.each(PAIRS)("%s sobre %s", (fg, bg, min) => {
    const ratio = contrast(resolve(vars, fg), resolve(vars, bg));
    expect(ratio, `${fg} sobre ${bg} = ${ratio.toFixed(2)}`).toBeGreaterThanOrEqual(min);
  });
});

it("todo tema da lista tem bloco no CSS (menos o Clássico, que é o :root)", () => {
  for (const { id } of UI_THEMES) {
    if (id !== "classic") expect(css).toContain(`:root[data-ui-theme="${id}"]`);
  }
});

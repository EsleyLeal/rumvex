import { describe, expect, it } from "vitest";
import { THEMES, themeById, themeOptions, toXtermTheme } from "./themes";

describe("temas do terminal", () => {
  it("Cockpit: paleta completa, normal e brilhante", () => {
    const xterm = toXtermTheme(themeById("cockpit"));
    expect(xterm).toMatchObject({
      background: "#000000",
      foreground: "#ececec",
      cursor: "#b4b4c0",
      cursorAccent: "#000000",
      red: "#ff6060",
      brightRed: "#ff8080",
      green: "#0eb06b",
      brightGreen: "#17ec92",
      magenta: "#fe4cfe",
      brightMagenta: "#fe7cfe",
      cyan: "#53cbee",
      blue: "#1295bd",
      brightWhite: "#cbcbcb",
    });
    expect(Object.keys(xterm)).toHaveLength(21);
    expect(themeOptions(themeById("cockpit"))).toMatchObject({
      fontFamily: expect.stringMatching(/^"Ubuntu Mono"/) as unknown,
      fontWeight: 500,
      drawBoldTextInBrightColors: true,
      cursorStyle: "block",
    });
  });

  it("Clássico: só o fundo; o resto fica com o padrão do xterm", () => {
    expect(toXtermTheme(themeById("classico"))).toEqual({ background: "#111418" });
  });

  it("tema desconhecido cai no padrão", () => {
    expect(themeById("nao-existe").id).toBe("cockpit");
    expect(new Set(THEMES.map((t) => t.id)).size).toBe(THEMES.length);
  });
});

import { describe, expect, it } from "vitest";

import {
  hiddenChars,
  pasteLines,
  pastePreview,
  pasteRunsCommand,
  rightClickPasteAsks,
  stripHidden,
  tabCount,
} from "./paste";

describe("colar com o botão direito", () => {
  it("conta as linhas que viram comando", () => {
    expect(pasteLines("192.0.2.1")).toEqual(["192.0.2.1"]);
    expect(pasteLines("show run\n")).toEqual(["show run"]);
    expect(pasteLines("interface Gi0/1\r\n shutdown\r\n")).toEqual([
      "interface Gi0/1",
      " shutdown",
    ]);
    expect(pasteLines("a\rb")).toEqual(["a", "b"]);
  });

  it("qualquer Enter pede confirmação, mesmo numa linha só", () => {
    expect(pasteRunsCommand("192.0.2.1")).toBe(false);
    expect(pasteRunsCommand("reload\n")).toBe(true);
    expect(pasteRunsCommand("reload\r")).toBe(true);
    expect(pasteRunsCommand("a\nb")).toBe(true);
  });

  it("prévia esconde invisíveis e troca de direção do texto", () => {
    expect(pastePreview(["show \u202erun"])).toBe("show ·run");
    expect(pastePreview(["a\u200bb\ufeff"])).toBe("a·b·");
  });

  it("prévia curta e sem caractere de controle", () => {
    const lines = Array.from({ length: 10 }, (_, i) => `linha ${i}`);
    expect(pastePreview(lines).split("\n")).toHaveLength(7);
    expect(pastePreview(["a\u001b[31mb"])).toBe("a·[31mb");
    expect(pastePreview(["x".repeat(200)])).toBe(`${"x".repeat(120)}…`);
  });
});

describe("caracteres invisíveis na caixa editável", () => {
  it("conta e remove controle e invisíveis, mas mantém Tab e quebras de linha", () => {
    const text = "show \u202erun\tx\r\nint\u200b g0\u001b[0m\n";
    expect(hiddenChars(text)).toBe(3);
    expect(stripHidden(text)).toBe("show run\tx\r\nint g0[0m\n");
    expect(hiddenChars("interface Gi0/1\n shutdown\n")).toBe(0);
  });

  it("pega também os invisíveis que a revisão apontou", () => {
    for (const c of ["\u00ad", "\u061c", "\u2028", "\u2060", "\ufe0f", "\u3164", "\u{e0041}"]) {
      expect(hiddenChars(`a${c}b`), c).toBe(1);
      expect(stripHidden(`a${c}b`)).toBe("ab");
    }
    expect(tabCount("rel\tx\t")).toBe(2);
  });
});

describe("colar com o botão direito", () => {
  it("texto com caractere oculto sempre pergunta, mesmo com a confirmação desligada", () => {
    for (const text of ["reload\u000f", "show\u200b run"]) {
      expect(rightClickPasteAsks(text, true)).toBe(true);
      expect(rightClickPasteAsks(text, false)).toBe(true);
    }
  });

  it("quebra de linha segue a preferência; texto simples cola direto", () => {
    expect(rightClickPasteAsks("reload\n", true)).toBe(true);
    expect(rightClickPasteAsks("reload\n", false)).toBe(false);
    expect(rightClickPasteAsks("show run", true)).toBe(false);
  });
});

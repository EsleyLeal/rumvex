import { describe, expect, it } from "vitest";

import {
  clock,
  DAMAGED_NOTE,
  duration,
  findMatches,
  GAP_NOTE,
  MAX_MATCHES,
  parsePage,
  period,
  size,
} from "./transcript";

const at = (h: number, m: number, s = 0, day = 22) =>
  new Date(2026, 11, day, h, m, s).getTime() / 1000;

describe("texto do histórico", () => {
  it("separa horário e texto e mantém linha vazia e tabulação", () => {
    const page = {
      text: "100\tSW# show\n101\t\n102\ta\tb\n",
      next: null,
      gap: false,
      damaged: false,
    };
    expect(parsePage(page)).toEqual([
      { at: 100, text: "SW# show" },
      { at: 101, text: "" },
      { at: 102, text: "a\tb" },
    ]);
  });

  it("avisa quando falta o meio ou o arquivo está danificado", () => {
    const lines = parsePage({ text: "1\tx\n", next: null, gap: true, damaged: true });
    expect(lines.map((l) => l.text)).toEqual([GAP_NOTE, "x", DAMAGED_NOTE]);
  });

  it("formata horário, período, duração e tamanho", () => {
    expect(clock(at(10, 3, 9))).toBe("[10:03:09] ");
    expect(period(at(10, 2), at(10, 31))).toBe("22/12/2026 10:02 às 10:31");
    expect(period(at(23, 50), at(0, 10, 0, 23))).toBe("22/12/2026 23:50 às 23/12/2026 00:10");
    expect([duration(0, 45), duration(0, 1740), duration(0, 7500), duration(5, 0)]).toEqual([
      "45 s",
      "29 min",
      "2 h 5 min",
      "0 s",
    ]);
    expect([size(10), size(30_000), size(5_242_880)]).toEqual(["10 B", "29 KB", "5,0 MB"]);
  });
});

describe("busca no histórico", () => {
  const lines = ["Gi0/3 is UP", "up up", "a.b"].map((text) => ({ at: 1, text }));

  it("acha todas, sem diferenciar maiúsculas", () => {
    expect(findMatches(lines, "up")).toEqual([
      { line: 0, start: 9, end: 11 },
      { line: 1, start: 0, end: 2 },
      { line: 1, start: 3, end: 5 },
    ]);
  });

  it("o que é digitado é texto, não expressão regular", () => {
    expect(findMatches(lines, ".")).toEqual([{ line: 2, start: 1, end: 2 }]);
    expect(findMatches(lines, "(")).toEqual([]);
    expect(findMatches(lines, "")).toEqual([]);
  });

  it("tem teto", () => {
    expect(findMatches([{ at: 1, text: "a".repeat(5000) }], "a")).toHaveLength(MAX_MATCHES);
  });
});

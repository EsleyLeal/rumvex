import { describe, expect, it } from "vitest";

import { describeLine } from "./ImportPreview";

describe("describeLine", () => {
  it("usa o nome da sessão quando há, senão o número da linha", () => {
    const names = new Map([[2, "sw-lab-01"]]);
    expect(describeLine(2, (line) => names.get(line))).toBe("sessão “sw-lab-01”");
    expect(describeLine(3, (line) => names.get(line))).toBe("linha 3");
    expect(describeLine(4)).toBe("linha 4");
  });

  it("nome com caractere de direção (bidi) ou invisível vira o número da linha", () => {
    expect(describeLine(2, () => "sw\u202Elab")).toBe("linha 2");
    expect(describeLine(2, () => "sw\u200Blab")).toBe("linha 2");
  });
});

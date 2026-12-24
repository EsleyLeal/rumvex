import { describe, expect, it } from "vitest";

import { resultsLabel } from "./SearchBar";

describe("resultsLabel", () => {
  it("mostra a posição e o total", () => {
    expect(resultsLabel("", null)).toBe("");
    expect(resultsLabel("vlan", null)).toBe("");
    expect(resultsLabel("vlan", { index: -1, count: 0 })).toBe("nada encontrado");
    expect(resultsLabel("vlan", { index: 2, count: 12 })).toBe("3 de 12");
    expect(resultsLabel("vlan", { index: -1, count: 1000 })).toBe("mais de 1000");
  });
});

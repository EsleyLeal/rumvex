import { describe, expect, it } from "vitest";

import { parseFontSize } from "./themePref";

describe("parseFontSize", () => {
  it("aceita só inteiros dentro dos limites do zoom", () => {
    expect(parseFontSize("14")).toBe(14);
    expect(parseFontSize("6")).toBe(6);
    expect(parseFontSize("32")).toBe(32);
    expect(parseFontSize(null)).toBeNull();
    expect(parseFontSize("5")).toBeNull();
    expect(parseFontSize("33")).toBeNull();
    expect(parseFontSize("12.5")).toBeNull();
    expect(parseFontSize("abc")).toBeNull();
  });
});

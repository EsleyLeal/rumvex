import { describe, expect, it } from "vitest";

import { clampWidth, MIN_WIDTH, TERMINAL_MIN } from "./sidebarWidth";

describe("clampWidth", () => {
  it("respeita o mínimo da barra", () => {
    expect(clampWidth(50, 1600)).toBe(MIN_WIDTH);
  });

  it("sempre sobra espaço para o terminal", () => {
    expect(clampWidth(1500, 1600)).toBe(1600 - TERMINAL_MIN);
  });

  it("largura no meio passa (arredondada)", () => {
    expect(clampWidth(412.6, 1600)).toBe(413);
  });

  it("janela muito estreita: fica no mínimo, nunca negativa", () => {
    expect(clampWidth(400, 300)).toBe(MIN_WIDTH);
  });
});

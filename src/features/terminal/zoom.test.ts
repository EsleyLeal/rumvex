import { describe, expect, it } from "vitest";

import { MAX_FONT, MIN_FONT, zoomedFont, zoomStep } from "./zoom";

describe("zoom", () => {
  it("soma ao tamanho do tema dentro dos limites", () => {
    expect(zoomedFont(11, 0)).toBe(11);
    expect(zoomedFont(11, 3)).toBe(14);
    expect(zoomedFont(11, -40)).toBe(MIN_FONT);
    expect(zoomedFont(11, 40)).toBe(MAX_FONT);
  });

  it("não acumula passos além do limite", () => {
    let delta = 0;
    for (let i = 0; i < 50; i++) delta = zoomStep(11, delta, 1);
    expect(zoomedFont(11, delta)).toBe(MAX_FONT);
    // Um passo para baixo já diminui (não precisa desfazer os passos perdidos).
    expect(zoomedFont(11, zoomStep(11, delta, -1))).toBe(MAX_FONT - 1);
  });
});

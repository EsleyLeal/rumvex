import { describe, expect, it } from "vitest";

import { needleAngle, shortestDelta, stepNeedle, type NeedleState } from "./compass";

const centro = { x: 100, y: 100 };

describe("needleAngle", () => {
  it("mouse a nordeste: agulha na posição do desenho (0°)", () => {
    expect(needleAngle(centro, { x: 150, y: 50 })).toBeCloseTo(0);
  });

  it("mouse à direita, embaixo e em cima", () => {
    expect(needleAngle(centro, { x: 200, y: 100 })).toBeCloseTo(45);
    expect(needleAngle(centro, { x: 100, y: 200 })).toBeCloseTo(135);
    expect(needleAngle(centro, { x: 100, y: 0 })).toBeCloseTo(-45);
  });
});

describe("shortestDelta", () => {
  it("vai pelo caminho mais curto", () => {
    expect(shortestDelta(170, -170)).toBeCloseTo(20);
    expect(shortestDelta(-170, 170)).toBeCloseTo(-20);
    expect(shortestDelta(0, 90)).toBeCloseTo(90);
    expect(shortestDelta(720, 10)).toBeCloseTo(10);
  });
});

describe("stepNeedle", () => {
  it("chega no alvo, passa um pouco (assentar) e para", () => {
    let state: NeedleState = { angle: 0, velocity: 0 };
    let passou = false;
    let quadros = 0;
    for (; quadros < 600; quadros++) {
      const next = stepNeedle(state, 90);
      if (next.angle > 90) passou = true;
      state = next;
      if (next.resting) break;
    }
    expect(passou).toBe(true);
    expect(quadros).toBeLessThan(600);
    expect(state).toMatchObject({ angle: 90, velocity: 0 });
  });

  it("parada no alvo continua parada", () => {
    expect(stepNeedle({ angle: 30, velocity: 0 }, 30).resting).toBe(true);
  });
});

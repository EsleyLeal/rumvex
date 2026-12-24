import { describe, expect, it } from "vitest";

import { DING_AT, NEEDLE_SETTLE, NEEDLE_START, tickTimes } from "./splashSound";

describe("tickTimes", () => {
  it("começa com a agulha e termina quando ela assenta", () => {
    const times = tickTimes();
    expect(times[0]).toBeCloseTo(NEEDLE_START);
    expect(times.at(-1)).toBeCloseTo(NEEDLE_SETTLE);
    expect(times).toHaveLength(9);
  });

  it("os tics desaceleram: cada intervalo maior que o anterior", () => {
    const times = tickTimes();
    const gaps = times.slice(1).map((t, i) => t - (times[i] ?? 0));
    for (let i = 1; i < gaps.length; i++) {
      expect(gaps[i] ?? 0).toBeGreaterThan(gaps[i - 1] ?? 0);
    }
  });

  it("o ding vem depois do último tic", () => {
    expect(DING_AT).toBeGreaterThan(tickTimes().at(-1) ?? Infinity);
  });

  it("com um tic só, ele fica no começo", () => {
    expect(tickTimes(1, 2, 1)).toEqual([1]);
  });
});

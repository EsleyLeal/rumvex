/** Menor e maior fonte do zoom (Ctrl + roda do mouse). */
export const MIN_FONT = 6;
export const MAX_FONT = 32;

/** Fonte da aba: a do tema mais o zoom, dentro dos limites. */
export function zoomedFont(base: number, delta: number): number {
  return Math.min(MAX_FONT, Math.max(MIN_FONT, Math.round(base + delta)));
}

/** Zoom depois de um passo (`+1` aumenta, `-1` diminui), sem passar dos limites. */
export function zoomStep(base: number, delta: number, step: 1 | -1): number {
  return zoomedFont(base, delta + step) - base;
}

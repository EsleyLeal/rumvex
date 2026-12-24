/**
 * Agulha da bússola da tela vazia: aponta para o mouse e assenta com uma leve oscilação,
 * como uma bússola de verdade. Funções puras (o componente só desenha).
 */

/** A ponta da agulha, no desenho, aponta para o nordeste (−45° em tela, y para baixo). */
const TIP_ANGLE = -45;

/** Rotação (graus) que faz a ponta apontar de `center` para `pointer`. */
export function needleAngle(
  center: { x: number; y: number },
  pointer: { x: number; y: number },
): number {
  const deg = (Math.atan2(pointer.y - center.y, pointer.x - center.x) * 180) / Math.PI;
  return deg - TIP_ANGLE;
}

/** Diferença mais curta de `from` até `to`, em (−180, 180]: a agulha nunca dá a volta longa. */
export function shortestDelta(from: number, to: number): number {
  const d = ((((to - from) % 360) + 540) % 360) - 180;
  return d === -180 ? 180 : d;
}

export interface NeedleState {
  angle: number;
  velocity: number;
}

/** Mola amortecida: puxa para o alvo e perde força; passa um pouco e volta (o "assentar"). */
const STIFFNESS = 0.08;
const DAMPING = 0.78;
/** Abaixo disso a agulha é dada como parada (graus e graus/quadro). */
const REST = 0.05;

/** Um quadro da animação. `resting` = pode parar o loop. */
export function stepNeedle(state: NeedleState, target: number): NeedleState & { resting: boolean } {
  const delta = shortestDelta(state.angle, target);
  const velocity = (state.velocity + delta * STIFFNESS) * DAMPING;
  const angle = state.angle + velocity;
  const resting = Math.abs(delta) < REST && Math.abs(velocity) < REST;
  return resting ? { angle: target, velocity: 0, resting } : { angle, velocity, resting };
}

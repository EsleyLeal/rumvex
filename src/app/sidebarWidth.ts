/**
 * Largura da barra de sessões escolhida pelo usuário (arrastando a borda). `null` = automática
 * (a do nome mais comprido). Só deste computador; nada sensível.
 */
const KEY = "rumvex.sessionsWidth";

/** Mais estreito que isso os nomes somem. */
export const MIN_WIDTH = 200;
/** Espaço que sempre sobra para o terminal. */
export const TERMINAL_MIN = 320;

/** Largura válida para a janela atual. */
export function clampWidth(width: number, windowWidth: number): number {
  const max = Math.max(MIN_WIDTH, windowWidth - TERMINAL_MIN);
  return Math.round(Math.min(Math.max(width, MIN_WIDTH), max));
}

export function readWidth(): number | null {
  try {
    const value = Number(localStorage.getItem(KEY));
    return Number.isFinite(value) && value >= MIN_WIDTH ? value : null;
  } catch {
    return null;
  }
}

export function writeWidth(width: number | null): void {
  try {
    if (width === null) localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, String(width));
  } catch {
    // Sem armazenamento: vale só até fechar o app.
  }
}

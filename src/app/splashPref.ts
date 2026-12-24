/**
 * Animação de abertura ligada? Vem ligada; só deste computador. Com "reduzir animações" do
 * Windows ligado, ela não aparece de qualquer jeito.
 */
const KEY = "rumvex.splash";

let enabled = (() => {
  try {
    return localStorage.getItem(KEY) !== "off";
  } catch {
    return true;
  }
})();

export function splashEnabled(): boolean {
  return enabled;
}

export function setSplashEnabled(on: boolean): void {
  enabled = on;
  try {
    localStorage.setItem(KEY, on ? "on" : "off");
  } catch {
    // Sem armazenamento: vale só até fechar o app.
  }
}

/** O Windows pede menos animação? */
export function prefersReducedMotion(): boolean {
  try {
    return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  } catch {
    return false;
  }
}

/** Mostrar a animação agora? */
export function shouldShowSplash(): boolean {
  return splashEnabled() && !prefersReducedMotion();
}

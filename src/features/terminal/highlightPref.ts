/**
 * Destaque de cores ligado? Vale para todas as abas SSH/Telnet, na hora. Só deste computador.
 * Vem ligado; só desliga se o usuário escolher. (A chave antiga, `highlightOff`, é ignorada:
 * quem tinha desligado sem querer volta a ver as cores.)
 */
const KEY = "rumvex.highlight";

let enabled = (() => {
  try {
    return localStorage.getItem(KEY) !== "off";
  } catch {
    return true;
  }
})();

export function highlightEnabled(): boolean {
  return enabled;
}

export function setHighlightEnabled(on: boolean): void {
  enabled = on;
  try {
    localStorage.setItem(KEY, on ? "on" : "off");
  } catch {
    // Sem armazenamento: vale só até fechar o app.
  }
}

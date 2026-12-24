/**
 * Confirmar antes de colar várias linhas com o botão direito? Vem ligado (um clique sem querer
 * não despeja config no equipamento). Só deste computador. O Ctrl+V nunca pergunta.
 */
const KEY = "rumvex.confirmPaste";

let enabled = (() => {
  try {
    return localStorage.getItem(KEY) !== "off";
  } catch {
    return true;
  }
})();

export function confirmPasteEnabled(): boolean {
  return enabled;
}

export function setConfirmPasteEnabled(on: boolean): void {
  enabled = on;
  try {
    localStorage.setItem(KEY, on ? "on" : "off");
  } catch {
    // Sem armazenamento: vale só até fechar o app.
  }
}

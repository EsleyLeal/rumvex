/** Preferências do painel, só deste computador. Nada sensível: apenas ligado/desligado. */
export type PanelPref = "hideCredentials" | "hideRecents" | "quickTelnet";

const key = (pref: PanelPref) => `rumvex.${pref}`;

export function readPref(pref: PanelPref): boolean {
  try {
    return localStorage.getItem(key(pref)) === "1";
  } catch {
    return false;
  }
}

export function writePref(pref: PanelPref, on: boolean): void {
  try {
    localStorage.setItem(key(pref), on ? "1" : "0");
  } catch {
    // Sem armazenamento: vale só até fechar o app.
  }
}

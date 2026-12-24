import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";

/** O que uma janela extra abre (espelha `WindowTarget`). */
export interface WindowTarget {
  protocol: "ssh" | "telnet";
  address: string;
  port: number;
}

/** Abre uma janela nova do Rumvex conectando em `target` (conexão nova, não move a aba). */
export function openWindow(target: WindowTarget): Promise<void> {
  return invoke<void>("window_open", {
    target: { protocol: target.protocol, address: target.address, port: target.port },
  });
}

/** O que esta janela deve abrir: só nas janelas extras, uma vez. */
export function windowTarget(): Promise<WindowTarget | null> {
  return invoke<WindowTarget | null>("window_target");
}

/** Esta é a janela principal? (As extras não verificam atualizações.) */
export function isMainWindow(): boolean {
  try {
    return getCurrentWindow().label === "main";
  } catch {
    return true;
  }
}

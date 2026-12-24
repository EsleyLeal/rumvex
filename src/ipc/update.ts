import { Channel, invoke } from "@tauri-apps/api/core";

/** Versão nova disponível (já conferida pelo backend contra o endereço oficial). */
export interface UpdateInfo {
  version: string;
  currentVersion: string;
  /** Novidades, texto puro. */
  notes: string | null;
}

export type UpdateProgress =
  { kind: "downloading"; percent: number | null } | { kind: "installing" };

/** Procura versão nova. `null` = já está na mais nova. Rejeita sem internet. */
export function checkUpdate(): Promise<UpdateInfo | null> {
  return invoke<UpdateInfo | null>("update_check");
}

/**
 * Baixa, confere a assinatura e instala a versão achada por `checkUpdate` (só se ainda for a
 * `version` que o usuário viu). Se der certo, o app fecha e reabre (a promessa não volta).
 */
export function installUpdate(
  version: string,
  onProgress: (progress: UpdateProgress) => void,
): Promise<void> {
  const channel = new Channel<UpdateProgress>((progress) => onProgress(progress));
  return invoke<void>("update_install", { version, onProgress: channel });
}

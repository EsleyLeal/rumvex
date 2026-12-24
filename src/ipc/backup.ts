import { invoke } from "@tauri-apps/api/core";

/** Backup gravado: só nomes, sem o caminho do usuário. */
export interface BackupInfo {
  /** Pasta do equipamento dentro de Documentos\Rumvex\Backups. */
  folder: string;
  fileName: string;
  /** A pasta Documentos é sincronizada com o OneDrive (o arquivo vai para a nuvem). */
  synced: boolean;
}

/**
 * Grava a configuração do host salvo num arquivo novo em Documentos\Rumvex\Backups. O nome e
 * a pasta vêm do host (IP e descrição); `takenAt` = "2026-12-18_1530".
 */
export function saveBackup(hostId: number, content: string, takenAt: string): Promise<BackupInfo> {
  return invoke<BackupInfo>("backup_save", { hostId, content, takenAt });
}

/** Data e hora locais no formato do nome do arquivo: `2026-12-18_1530`. */
export function backupTimestamp(date: Date): string {
  const two = (n: number) => String(n).padStart(2, "0");
  return (
    `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}_` +
    `${two(date.getHours())}${two(date.getMinutes())}`
  );
}

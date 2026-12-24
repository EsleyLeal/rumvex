import { Channel, invoke } from "@tauri-apps/api/core";

import type { CommandError, CommandErrorKind } from "./error";

/** Espelha `ShellKind` de `src-tauri/src/commands/session.rs`. Lista fechada. */
export type ShellKind = "powershell" | "cmd" | "wsl" | "system";

/** Id de sessão devolvido pelo backend (u64; cabe em `number` com folga). */
export type SessionId = number;

/** Espelha `ExitInfo` (serde camelCase). */
export interface ExitInfo {
  /** `null` = código desconhecido. */
  code: number | null;
  /** A conexão caiu (rede/VPN/keepalive). Sempre `false` no shell local. */
  connectionLost: boolean;
}

/** Erros dos comandos de sessão (mesmo tipo de todos os comandos). */
export type SessionErrorKind = CommandErrorKind;
export type SessionError = CommandError;

/** Maior envio aceito por `writeSession`, em bytes UTF-8 (igual a `MAX_WRITE` no Rust). */
export const MAX_WRITE_BYTES = 64 * 1024;

export interface OpenLocalSessionOptions {
  shell: ShellKind;
  cols: number;
  rows: number;
  /** Lote de saída crua do terminal, na ordem. */
  onOutput: (bytes: Uint8Array) => void;
  /** Fim da sessão; chamado uma vez, depois do último lote. */
  onExit: (info: ExitInfo) => void;
}

/** Abre um shell local. Os callbacks valem até `onExit`. */
export function openLocalSession(options: OpenLocalSessionOptions): Promise<SessionId> {
  const onOutput = new Channel<ArrayBuffer>((buffer) => {
    options.onOutput(new Uint8Array(buffer));
  });
  const onExit = new Channel<ExitInfo>((info) => {
    options.onExit(info);
  });
  return invoke<SessionId>("session_open_local", {
    shell: options.shell,
    cols: options.cols,
    rows: options.rows,
    onOutput,
    onExit,
  });
}

/** Envia texto digitado/colado. Textos acima de `MAX_WRITE_BYTES` devem ser fatiados antes. */
export function writeSession(id: SessionId, data: string): Promise<void> {
  return invoke<void>("session_write", { id, data });
}

/** Informa o novo tamanho do terminal (colunas × linhas). */
export function resizeSession(id: SessionId, cols: number, rows: number): Promise<void> {
  return invoke<void>("session_resize", { id, cols, rows });
}

/** Encerra a sessão. Idempotente. */
export function closeSession(id: SessionId): Promise<void> {
  return invoke<void>("session_close", { id });
}

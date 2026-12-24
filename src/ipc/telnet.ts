import { Channel, invoke } from "@tauri-apps/api/core";

import type { ExitInfo, SessionId } from "./session";
import type { SshEvent } from "./ssh";

/** Espelha `TelnetEvent`: os eventos de nome e o do histórico, iguais aos do SSH. */
export type TelnetEvent = Extract<
  SshEvent,
  | { type: "nameDetected" }
  | { type: "nameNeeded" }
  | { type: "nameDiffers" }
  | { type: "historyStatus" }
>;

/** Espelha `LoginField`: parte de um login salvo. */
export type LoginField = "username" | "password" | "enable";

/**
 * Digita na sessão Telnet parte de um login salvo, seguida de Enter. A senha vai do cofre direto
 * para a sessão: nunca passa por aqui.
 */
export function sendLogin(
  sessionId: SessionId,
  credentialId: number,
  field: LoginField,
): Promise<void> {
  return invoke<void>("session_send_login", { sessionId, credentialId, field });
}

/** Espelha `OpenedTelnet`. */
export interface OpenedTelnet {
  sessionId: SessionId;
  address: string;
  port: number;
  hostId: number | null;
  description: string | null;
  /** Conectou, mas não deu para salvar o host. */
  saveFailed: boolean;
}

export interface OpenTelnetSessionOptions {
  address: string;
  /** Padrão 23. */
  port?: number;
  cols: number;
  rows: number;
  /** Lote de saída crua do terminal, na ordem. */
  onOutput: (bytes: Uint8Array) => void;
  /** Fim da sessão; chamado uma vez, depois do último lote. */
  onExit: (info: ExitInfo) => void;
  onEvent: (event: TelnetEvent) => void;
}

/**
 * Conecta por Telnet (**texto puro**) e abre a sessão. Usuário e senha são pedidos pelo próprio
 * equipamento, no terminal.
 */
export function openTelnetSession(options: OpenTelnetSessionOptions): Promise<OpenedTelnet> {
  const onOutput = new Channel<ArrayBuffer>((buffer) => {
    options.onOutput(new Uint8Array(buffer));
  });
  const onExit = new Channel<ExitInfo>((info) => {
    options.onExit(info);
  });
  const onEvent = new Channel<TelnetEvent>((event) => {
    options.onEvent(event);
  });
  return invoke<OpenedTelnet>("session_open_telnet", {
    request: {
      address: options.address,
      port: options.port ?? null,
      cols: options.cols,
      rows: options.rows,
    },
    onOutput,
    onExit,
    onEvent,
  });
}

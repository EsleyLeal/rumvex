import { Channel, invoke } from "@tauri-apps/api/core";

import type { ExitInfo, SessionId } from "./session";

/** Espelha `SerialPortInfo`: uma porta serial do sistema. */
export interface SerialPortInfo {
  name: string;
  description: string | null;
}

/** Lista as portas seriais disponíveis (COM3, /dev/ttyUSB0…), em ordem de nome. */
export function listSerialPorts(): Promise<SerialPortInfo[]> {
  return invoke<SerialPortInfo[]>("serial_list_ports");
}

/** Espelha `OpenedSerial`. */
export interface OpenedSerial {
  sessionId: SessionId;
  path: string;
  baud: number;
}

export interface OpenSerialSessionOptions {
  /** Caminho da porta: COM3, /dev/ttyUSB0. */
  path: string;
  /** Velocidade em bps (ex.: 9600, 115200). */
  baud: number;
  cols: number;
  rows: number;
  /** Lote de saída crua do terminal, na ordem. */
  onOutput: (bytes: Uint8Array) => void;
  /** Fim da sessão; chamado uma vez, depois do último lote. */
  onExit: (info: ExitInfo) => void;
}

/**
 * Abre o console serial (**texto puro**, por cabo; não usa rede). Usuário e senha, se houver, são
 * pedidos pelo próprio equipamento na linha.
 */
export function openSerialSession(options: OpenSerialSessionOptions): Promise<OpenedSerial> {
  const onOutput = new Channel<ArrayBuffer>((buffer) => {
    options.onOutput(new Uint8Array(buffer));
  });
  const onExit = new Channel<ExitInfo>((info) => {
    options.onExit(info);
  });
  return invoke<OpenedSerial>("session_open_serial", {
    request: {
      path: options.path,
      baud: options.baud,
      cols: options.cols,
      rows: options.rows,
    },
    onOutput,
    onExit,
  });
}

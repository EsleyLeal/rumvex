import { MAX_WRITE_BYTES, type SessionError, type SessionId } from "../../ipc/session";
import { splitUtf8, utf8ByteLength } from "./chunk";

export interface InputQueueOptions {
  /** Envia um pedaço (≤ `MAX_WRITE_BYTES`). Normalmente `writeSession`. */
  write: (id: SessionId, data: string) => Promise<void>;
  /** Espera entre tentativas quando o backend responde `busy`. */
  delay?: (ms: number) => Promise<void>;
  /** Avisado quando um envio falha de vez (sessão encerrada, erro inesperado). */
  onError?: (error: unknown) => void;
}

/** Teto do que pode ficar pendente na fila (protege a memória do webview). */
export const MAX_PENDING_BYTES = 8 * 1024 * 1024;

export interface InputQueue {
  /** Define a sessão. O que foi digitado antes disso é enviado agora, na ordem. */
  setSession: (id: SessionId) => void;
  /** Enfileira texto digitado/colado. Acima de `MAX_PENDING_BYTES` pendentes, recusa e avisa `onError`. */
  send: (data: string) => void;
  /** Para de enviar; o que estiver pendente é descartado. */
  dispose: () => void;
}

const MAX_BUSY_RETRIES = 50;
const BUSY_DELAY_MS = 10;

function isBusy(error: unknown): boolean {
  return (error as Partial<SessionError> | null)?.kind === "busy";
}

const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/**
 * Fila de entrada de um terminal:
 * - guarda o que chega antes de a sessão existir (ex.: a resposta do xterm ao pedido de
 *   posição do cursor que o ConPTY faz ao abrir; sem ela o shell não inicia);
 * - envia um pedaço por vez, na ordem;
 * - fatia textos acima de 64 KB sem quebrar caracteres;
 * - tenta de novo quando o backend responde `busy`.
 */
export function createInputQueue(options: InputQueueOptions): InputQueue {
  const delay = options.delay ?? wait;
  const pending: string[] = [];
  /** Bytes UTF-8 pendentes. */
  let pendingBytes = 0;
  const sizeOf = utf8ByteLength;
  let sessionId: SessionId | null = null;
  let running = false;
  let disposed = false;

  async function sendWithRetry(id: SessionId, chunk: string): Promise<void> {
    for (let attempt = 0; ; attempt++) {
      if (disposed) return;
      try {
        await options.write(id, chunk);
        return;
      } catch (error) {
        if (!isBusy(error) || attempt >= MAX_BUSY_RETRIES) throw error;
        await delay(BUSY_DELAY_MS);
      }
    }
  }

  async function drain(): Promise<void> {
    if (running) return;
    running = true;
    try {
      while (!disposed && sessionId !== null && pending.length > 0) {
        const chunk = pending.shift() as string;
        pendingBytes -= sizeOf(chunk);
        try {
          await sendWithRetry(sessionId, chunk);
        } catch (error) {
          pending.length = 0;
          pendingBytes = 0;
          options.onError?.(error);
        }
      }
    } finally {
      running = false;
    }
  }

  return {
    setSession(id) {
      sessionId = id;
      void drain();
    },
    send(data) {
      if (disposed || data === "") return;
      if (pendingBytes + sizeOf(data) > MAX_PENDING_BYTES) {
        options.onError?.({
          kind: "tooLarge",
          message: `entrada grande demais (máximo ${MAX_PENDING_BYTES / (1024 * 1024)} MB pendentes)`,
        } satisfies SessionError);
        return;
      }
      pending.push(...splitUtf8(data, MAX_WRITE_BYTES));
      pendingBytes += sizeOf(data);
      void drain();
    },
    dispose() {
      disposed = true;
      pending.length = 0;
      pendingBytes = 0;
    },
  };
}

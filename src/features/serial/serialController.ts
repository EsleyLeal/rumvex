import { isCommandError } from "../../ipc/error";
import { openSerialSession } from "../../ipc/serial";
import { closeSession, type ExitInfo, type SessionId } from "../../ipc/session";
import type { TerminalHandle } from "../terminal/handle";
import type { SerialAction } from "./serialConnection";

/** As chamadas ao backend que o controlador usa (trocadas por dublês nos testes). */
export interface SerialIpc {
  openSerialSession: typeof openSerialSession;
  closeSession: typeof closeSession;
}

export interface SerialControllerOptions {
  path: string;
  baud: number;
  terminal: TerminalHandle;
  dispatch: (action: SerialAction) => void;
  ipc?: SerialIpc;
}

export interface SerialController {
  /** Conecta. Também serve para "tentar de novo" e "reconectar". */
  start(): void;
  focusTerminal(): void;
  dispose(): void;
}

const ignore = () => undefined;

/**
 * Orquestra a conexão serial de uma aba. Como no Telnet, cada tentativa tem um número: resposta
 * de tentativa antiga é descartada, e sessão que abrir tarde demais é encerrada.
 */
export function createSerialController(options: SerialControllerOptions): SerialController {
  const ipc = options.ipc ?? { openSerialSession, closeSession };
  const { path, baud, terminal, dispatch } = options;
  let attempt = 0;
  let disposed = false;
  let sessionId: SessionId | null = null;

  const isCurrent = (n: number) => !disposed && n === attempt;

  function nextAttempt(): number {
    attempt += 1;
    if (sessionId !== null) {
      void ipc.closeSession(sessionId).catch(ignore);
      sessionId = null;
    }
    terminal.detach();
    return attempt;
  }

  async function connect() {
    const n = nextAttempt();
    dispatch({ type: "connect" });
    terminal.notice(`abrindo ${path} a ${baud} bps (texto puro, por cabo)…`);
    const { cols, rows } = terminal.size();
    let opened = false;
    const early: ExitInfo[] = [];
    const finish = (info: ExitInfo) => {
      sessionId = null;
      terminal.detach();
      terminal.notice(info.connectionLost ? "cabo removido ou porta perdida" : "sessão encerrada");
      dispatch({ type: "exited", info });
    };
    try {
      const result = await ipc.openSerialSession({
        path,
        baud,
        cols,
        rows,
        onOutput: (bytes) => {
          if (isCurrent(n)) terminal.write(bytes);
        },
        onExit: (info) => {
          if (!isCurrent(n)) return;
          if (opened) finish(info);
          else early.push(info);
        },
      });
      if (!isCurrent(n)) {
        void ipc.closeSession(result.sessionId).catch(ignore);
        return;
      }
      opened = true;
      dispatch({ type: "opened", sessionId: result.sessionId });
      const [ended] = early;
      if (ended) {
        finish(ended);
        return;
      }
      sessionId = result.sessionId;
      terminal.attach(result.sessionId);
      terminal.focus();
    } catch (error) {
      if (!isCurrent(n)) return;
      const commandError = isCommandError(error)
        ? error
        : { kind: "internal" as const, message: "erro interno" };
      terminal.notice(commandError.message);
      dispatch({ type: "failed", error: commandError });
    }
  }

  return {
    start() {
      if (!disposed) void connect();
    },
    focusTerminal() {
      if (!disposed) terminal.focus();
    },
    dispose() {
      if (disposed) return;
      nextAttempt();
      disposed = true;
    },
  };
}

import { isCommandError } from "../../ipc/error";
import { closeSession, type ExitInfo, type SessionId } from "../../ipc/session";
import { openTelnetSession } from "../../ipc/telnet";
import { formatTarget } from "../ssh/target";
import type { TerminalHandle } from "../terminal/handle";
import { TELNET_PORT, type TelnetAction } from "./telnetConnection";

/** As chamadas ao backend que o controlador usa (trocadas por dublês nos testes). */
export interface TelnetIpc {
  openTelnetSession: typeof openTelnetSession;
  closeSession: typeof closeSession;
}

export interface TelnetControllerOptions {
  address: string;
  port?: number;
  terminal: TerminalHandle;
  dispatch: (action: TelnetAction) => void;
  /** Host ou nome salvos mudaram: recarregar a árvore. */
  onSaved?: () => void;
  ipc?: TelnetIpc;
}

export interface TelnetController {
  /** Conecta. Também serve para "tentar de novo" e "reconectar". */
  start(): void;
  focusTerminal(): void;
  dispose(): void;
}

/** Tempo para o login antes de pedir o nome de um host que o prompt não identificou. */
export const NAME_TIMEOUT_MS = 20_000;

const ignore = () => undefined;

/**
 * Orquestra a conexão Telnet de uma aba. Como no SSH, cada tentativa tem um número: resposta de
 * tentativa antiga é descartada, e sessão que abrir tarde demais é encerrada.
 */
export function createTelnetController(options: TelnetControllerOptions): TelnetController {
  const ipc = options.ipc ?? { openTelnetSession, closeSession };
  const { address, port, terminal, dispatch } = options;
  let attempt = 0;
  let disposed = false;
  let sessionId: SessionId | null = null;
  let nameTimer: ReturnType<typeof setTimeout> | undefined;

  const isCurrent = (n: number) => !disposed && n === attempt;

  function nextAttempt(): number {
    attempt += 1;
    clearTimeout(nameTimer);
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
    terminal.notice(
      `conectando a ${formatTarget(address, port, TELNET_PORT)} por Telnet (texto puro)…`,
    );
    const { cols, rows } = terminal.size();
    let opened = false;
    const early: ExitInfo[] = [];
    const finish = (info: ExitInfo) => {
      sessionId = null;
      terminal.detach();
      terminal.notice(info.connectionLost ? "conexão perdida" : "sessão encerrada");
      dispatch({ type: "exited", info });
    };
    try {
      const result = await ipc.openTelnetSession({
        address,
        port,
        cols,
        rows,
        onOutput: (bytes) => {
          if (isCurrent(n)) terminal.write(bytes);
        },
        onExit: (info) => {
          if (!isCurrent(n)) return;
          // O fim pode chegar antes da resposta do `open`: aplica depois do "opened".
          if (opened) finish(info);
          else early.push(info);
        },
        onEvent: (event) => {
          if (!isCurrent(n)) return;
          dispatch(event);
          if (event.type === "nameDetected") options.onSaved?.();
        },
      });
      if (!isCurrent(n)) {
        // Aba fechada ou nova tentativa enquanto conectava.
        void ipc.closeSession(result.sessionId).catch(ignore);
        return;
      }
      opened = true;
      dispatch({ type: "opened", info: result });
      if (result.saveFailed) terminal.notice("conectado, mas não deu para salvar o host");
      options.onSaved?.();
      const [ended] = early;
      if (ended) {
        finish(ended);
        return;
      }
      sessionId = result.sessionId;
      terminal.attach(result.sessionId);
      nameTimer = setTimeout(() => dispatch({ type: "nameTimeout" }), NAME_TIMEOUT_MS);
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

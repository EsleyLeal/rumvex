import {
  closeSession,
  openLocalSession,
  type SessionError,
  type SessionId,
  type ShellKind,
} from "../../ipc/session";
import type { TerminalDriver } from "./handle";

function messageOf(error: unknown): string {
  return (error as Partial<SessionError> | null)?.message ?? String(error);
}

/** Como instalar o WSL, mostrado quando a aba Linux não abre. */
export const WSL_HELP =
  "O Linux (WSL) não parece instalado neste PC. Para instalar: abra o PowerShell como " +
  "administrador e rode  wsl --install  (pode pedir reinício e, em PC da empresa, liberação da TI).";

/** Encerrar com erro logo depois de abrir = o WSL não subiu (ex.: nenhuma distribuição). */
export const WSL_QUICK_EXIT_MS = 5000;

/** Mensagem de fim da aba. Na aba Linux que caiu com erro logo de cara, junta a ajuda do WSL. */
export function exitNotice(shell: ShellKind, code: number | null, elapsedMs: number): string {
  const base = code === null ? "processo encerrado" : `processo encerrado (código ${code})`;
  const failedAtStart = code !== 0 && elapsedMs < WSL_QUICK_EXIT_MS;
  return shell === "wsl" && failedAtStart ? `${base}. ${WSL_HELP}` : base;
}

/** Abre um shell local no terminal e o encerra quando a aba fecha. */
export function localDriver(shell: ShellKind): TerminalDriver {
  return (terminal) => {
    let disposed = false;
    let sessionId: SessionId | null = null;
    const { cols, rows } = terminal.size();
    const startedAt = Date.now();

    openLocalSession({
      shell,
      cols,
      rows,
      onOutput: (bytes) => terminal.write(bytes),
      onExit: ({ code }) => {
        sessionId = null;
        terminal.detach();
        terminal.notice(exitNotice(shell, code, Date.now() - startedAt));
      },
    })
      .then((id) => {
        if (disposed) {
          // Aba fechada enquanto o shell abria.
          void closeSession(id).catch(() => undefined);
          return;
        }
        sessionId = id;
        terminal.attach(id);
      })
      .catch((error: unknown) =>
        terminal.notice(shell === "wsl" ? WSL_HELP : `erro ao abrir o shell: ${messageOf(error)}`),
      );

    return () => {
      disposed = true;
      if (sessionId !== null) void closeSession(sessionId).catch(() => undefined);
    };
  };
}

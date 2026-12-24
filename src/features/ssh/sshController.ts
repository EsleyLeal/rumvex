import { isCommandError, type CommandError } from "../../ipc/error";
import { closeSession, type SessionId } from "../../ipc/session";
import {
  answerHostKey,
  openSshSession,
  prepareSsh,
  type LoginInput,
  type SshEvent,
} from "../../ipc/ssh";
import type { CredentialInfo } from "../../ipc/hosts";
import type { TerminalHandle } from "../terminal/handle";
import type { SshAction } from "./sshConnection";
import { formatTarget } from "./target";

/** As chamadas ao backend que o controlador usa (trocadas por dublês nos testes). */
export interface SshIpc {
  prepareSsh: typeof prepareSsh;
  openSshSession: typeof openSshSession;
  answerHostKey: typeof answerHostKey;
  closeSession: typeof closeSession;
}

const realIpc: SshIpc = { prepareSsh, openSshSession, answerHostKey, closeSession };

export interface SshControllerOptions {
  address: string;
  port?: number;
  terminal: TerminalHandle;
  dispatch: (action: SshAction) => void;
  /** Host, credencial ou nome salvos mudaram: recarregar a árvore. */
  onSaved?: () => void;
  ipc?: SshIpc;
}

export interface StartOptions {
  /** "Tentar com algoritmos legados": só nesta tentativa. */
  legacy?: boolean;
  /** "É outro equipamento": pede login e pergunta a chave nova. Só nesta tentativa. */
  replace?: boolean;
}

/**
 * Login salvo escolhido no diálogo. Usuário e chave vão junto para o diálogo, se reabrir, pedir a
 * senha certa: a da chave nunca pode ser digitada no campo da senha de login, nem o contrário.
 */
export type SavedLogin = Pick<CredentialInfo, "id" | "username" | "keyPath">;

export interface SshController {
  /** Consulta o que está salvo e conecta (ou pede login). Também serve para "tentar de novo". */
  start(options?: StartOptions): void;
  /** Conecta com o login digitado. A senha não fica guardada aqui. */
  submitLogin(login: LoginInput): void;
  /** Conecta com um login salvo escolhido no diálogo (só o número; a senha fica no cofre). */
  useCredential(credential: SavedLogin): void;
  cancelLogin(): void;
  answerHostKey(promptId: number, accept: boolean): void;
  /** Devolve o foco ao terminal (depois de responder à faixa de nome). */
  focusTerminal(): void;
  /** Fecha a aba: encerra a sessão e recusa uma pergunta de host key aberta. */
  dispose(): void;
}

function toCommandError(error: unknown): CommandError {
  return isCommandError(error) ? error : { kind: "internal", message: "erro interno" };
}

const ignore = () => undefined;

/**
 * Orquestra a conexão SSH de uma aba. Cada tentativa tem um número: respostas de uma
 * tentativa antiga (aba fechada, "tentar de novo") são descartadas, e uma sessão que abrir
 * tarde demais é encerrada.
 */
export function createSshController(options: SshControllerOptions): SshController {
  const ipc = options.ipc ?? realIpc;
  const { terminal, dispatch } = options;
  let address = options.address;
  let port = options.port;
  /**
   * "Tentar com legado": vale só para a próxima conexão (o backend grava no host se ela abrir).
   * Depois volta a valer o salvo no host, para o "Reconectar" não religar o que o usuário
   * desligou na árvore.
   */
  let legacyRequest: boolean | undefined;
  /** Vale até a próxima chamada de `start`, para o login errado poder ser corrigido. */
  let replaceRequest = false;
  let attempt = 0;
  let disposed = false;
  let sessionId: SessionId | null = null;
  let openPrompt: number | null = null;

  const isCurrent = (n: number) => !disposed && n === attempt;

  /** Nova tentativa: invalida a anterior. */
  function nextAttempt(): number {
    attempt += 1;
    if (openPrompt !== null) {
      void ipc.answerHostKey(openPrompt, false).catch(ignore);
      openPrompt = null;
    }
    if (sessionId !== null) {
      void ipc.closeSession(sessionId).catch(ignore);
      sessionId = null;
    }
    terminal.detach();
    return attempt;
  }

  function handleEvent(n: number, event: SshEvent) {
    if (!isCurrent(n)) {
      // Pergunta de uma tentativa abandonada: nunca confiar na chave.
      if (event.type === "hostKeyPrompt" || event.type === "legacyPrompt")
        void ipc.answerHostKey(event.promptId, false).catch(ignore);
      return;
    }
    switch (event.type) {
      case "hostKeyPrompt":
        // Uma pergunta por conexão; se vier outra, a anterior é recusada.
        if (openPrompt !== null && openPrompt !== event.promptId) {
          void ipc.answerHostKey(openPrompt, false).catch(ignore);
        }
        openPrompt = event.promptId;
        dispatch({
          type: "hostKeyPrompt",
          question: {
            promptId: event.promptId,
            address: event.address,
            port: event.port,
            algorithm: event.algorithm,
            fingerprint: event.fingerprint,
            previousFingerprint: event.previousFingerprint,
          },
        });
        break;
      case "legacyPrompt":
        if (openPrompt !== null && openPrompt !== event.promptId) {
          void ipc.answerHostKey(openPrompt, false).catch(ignore);
        }
        openPrompt = event.promptId;
        dispatch({
          type: "legacyPrompt",
          question: { promptId: event.promptId, kind: event.kind, known: event.known },
        });
        break;
      case "hostKeyPromptClosed":
        if (openPrompt === event.promptId) openPrompt = null;
        dispatch({ type: "hostKeyClosed", promptId: event.promptId });
        break;
      case "nameDetected":
        dispatch({ type: "nameDetected", name: event.name });
        options.onSaved?.();
        break;
      case "nameNeeded":
        dispatch({ type: "nameNeeded", suggestion: event.suggestion });
        break;
      case "nameDiffers":
        dispatch({ type: "nameDiffers", saved: event.saved, detected: event.detected });
        break;
      case "historyStatus":
        dispatch({ type: "historyStatus", status: event.status });
        break;
    }
  }

  async function connect(login?: LoginInput, chosen?: SavedLogin) {
    const n = nextAttempt();
    const legacy = legacyRequest;
    legacyRequest = undefined;
    const replace = replaceRequest;
    dispatch({
      type: "connect",
      username: login?.username ?? chosen?.username,
      keyPath: login ? (login.keyPath ?? null) : chosen?.keyPath,
      legacy,
      replace,
    });
    terminal.notice(`conectando a ${formatTarget(address, port)}…`);
    const { cols, rows } = terminal.size();
    let opened = false;
    let earlyExit: Parameters<typeof dispatch>[0] | null = null;
    try {
      const result = await ipc.openSshSession({
        address,
        port,
        login,
        credentialId: chosen?.id,
        legacyAlgorithms: legacy,
        replaceEquipment: replace,
        cols,
        rows,
        onOutput: (bytes) => {
          if (isCurrent(n)) terminal.write(bytes);
        },
        onExit: (info) => {
          if (!isCurrent(n)) return;
          const exit = { type: "exited", info } as const;
          // O fim pode chegar antes da resposta do `open`: aplica depois do "opened".
          if (!opened) {
            earlyExit = exit;
            return;
          }
          sessionId = null;
          terminal.detach();
          terminal.notice(info.connectionLost ? "conexão perdida" : "sessão encerrada");
          dispatch(exit);
        },
        onEvent: (event) => handleEvent(n, event),
      });
      if (!isCurrent(n)) {
        // Aba fechada ou nova tentativa enquanto conectava.
        void ipc.closeSession(result.sessionId).catch(ignore);
        return;
      }
      opened = true;
      openPrompt = null;
      address = result.address;
      port = result.port;
      dispatch({ type: "opened", info: result });
      if (result.saveFailed) terminal.notice("conectado, mas não deu para salvar o host");
      options.onSaved?.();
      if (earlyExit) {
        void ipc.closeSession(result.sessionId).catch(ignore);
        terminal.notice("sessão encerrada");
        dispatch(earlyExit);
        return;
      }
      sessionId = result.sessionId;
      terminal.attach(result.sessionId);
      terminal.focus();
    } catch (error) {
      if (!isCurrent(n)) return;
      openPrompt = null;
      const commandError = toCommandError(error);
      terminal.notice(commandError.message);
      dispatch({ type: "failed", error: commandError });
    }
  }

  async function start(startOptions?: StartOptions) {
    replaceRequest = startOptions?.replace ?? false;
    legacyRequest = startOptions?.legacy ? true : undefined;
    const n = nextAttempt();
    dispatch({ type: "prepare" });
    try {
      const saved = await ipc.prepareSsh(address, port);
      // Outro equipamento: o login salvo é do antigo, então sempre pede.
      const info = replaceRequest
        ? { ...saved, credential: null, needsLogin: true, legacyAlgorithms: false }
        : saved;
      if (!isCurrent(n)) return;
      address = info.address;
      port = info.port;
      dispatch({ type: "prepared", info });
      if (!info.needsLogin) await connect();
    } catch (error) {
      if (!isCurrent(n)) return;
      dispatch({ type: "failed", error: toCommandError(error) });
    }
  }

  return {
    start(startOptions) {
      if (!disposed) void start(startOptions);
    },
    submitLogin(login) {
      if (!disposed) void connect(login);
    },
    useCredential(credential) {
      if (!disposed) void connect(undefined, credential);
    },
    cancelLogin() {
      if (!disposed) dispatch({ type: "loginCancelled" });
    },
    answerHostKey(promptId, accept) {
      if (disposed || openPrompt !== promptId) return;
      openPrompt = null;
      // `notFound` = a pergunta já expirou; o resultado chega pelo `open`.
      void ipc.answerHostKey(promptId, accept).catch(ignore);
      dispatch({ type: "hostKeyClosed", promptId });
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

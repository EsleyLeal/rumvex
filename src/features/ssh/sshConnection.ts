import type { CommandError } from "../../ipc/error";
import type { HistoryStatus } from "../../ipc/history";
import type { CredentialInfo } from "../../ipc/hosts";
import type { ExitInfo } from "../../ipc/session";
import type { OpenedSsh, SshPrepared } from "../../ipc/ssh";

/** Pergunta de host key aberta (espelha o evento `hostKeyPrompt`). */
export interface HostKeyQuestion {
  promptId: number;
  address: string;
  port: number;
  algorithm: string;
  fingerprint: string;
  /** Chave que será substituída; `null` = primeira conexão. */
  previousFingerprint: string | null;
}

/** "Conectar com algoritmos legados?" aberta (espelha o evento `legacyPrompt`). */
export interface LegacyQuestion {
  promptId: number;
  /** O que não bateu: kex, cipher, mac… */
  kind: string;
  /** Já conectou com algoritmos modernos: pode ser interceptação. */
  known: boolean;
}

/** Em que ponto a conexão da aba está. Nenhuma fase guarda senha. */
export type SshPhase =
  | { kind: "preparing" }
  | { kind: "login"; error: string | null }
  | { kind: "connecting"; hostKey: HostKeyQuestion | null; legacyAsk?: LegacyQuestion | null }
  | { kind: "connected" }
  | {
      kind: "failed";
      error: CommandError;
      /** Host key mudou: sem "aceitar mesmo assim". */
      blocked: boolean;
      /** Nenhum algoritmo em comum e o legado está desligado. */
      offerLegacy: boolean;
    }
  | { kind: "cancelled" }
  | { kind: "ended"; lost: boolean; code: number | null };

/** Aviso sobre o nome do equipamento, numa faixa que não atrapalha o terminal. */
export type NamingHint =
  /** Prompt genérico: pedir o nome do cliente. */
  | { kind: "ask"; suggestion: string | null }
  /** O prompt mostra outro nome: talvez o IP tenha passado para outro cliente. */
  | { kind: "differs"; saved: string; detected: string };

export interface SshState {
  address: string;
  port: number | null;
  description: string | null;
  /** Usuário para pré-preencher o login (o sugerido ou o último digitado). */
  username: string;
  /** Arquivo da chave SSH para pré-preencher o login; `null` = login por senha. */
  keyPath: string | null;
  /** Credencial do host, sem senha (para o aviso de "salvar"). */
  credential: CredentialInfo | null;
  /** Algoritmos legados nesta conexão (aviso na aba). */
  legacy: boolean;
  /** Host salvo desta conexão (`null` antes de conectar ou se não deu para salvar). */
  hostId: number | null;
  naming: NamingHint | null;
  /** Histórico de sessão desta conexão (sinal na aba). */
  history: HistoryStatus;
  phase: SshPhase;
}

export type SshAction =
  | { type: "prepare" }
  | { type: "prepared"; info: SshPrepared }
  /** `replace` = outro equipamento no mesmo endereço: o nome antigo não vale mais. */
  | {
      type: "connect";
      username?: string;
      /** `null` = login por senha; ausente = login salvo. */
      keyPath?: string | null;
      legacy?: boolean;
      replace?: boolean;
    }
  | { type: "loginCancelled" }
  | { type: "hostKeyPrompt"; question: HostKeyQuestion }
  | { type: "hostKeyClosed"; promptId: number }
  | { type: "legacyPrompt"; question: LegacyQuestion }
  | { type: "opened"; info: OpenedSsh }
  | { type: "failed"; error: CommandError }
  | { type: "nameDetected"; name: string }
  | { type: "nameNeeded"; suggestion: string | null }
  | { type: "nameDiffers"; saved: string; detected: string }
  /** Respondeu à faixa: com o nome novo, ou `null` para deixar como está. */
  | { type: "namingDone"; name: string | null }
  | { type: "historyStatus"; status: HistoryStatus }
  | { type: "exited"; info: ExitInfo };

export function initialSshState(address: string, port?: number): SshState {
  return {
    address,
    port: port ?? null,
    description: null,
    username: "",
    keyPath: null,
    credential: null,
    legacy: false,
    hostId: null,
    naming: null,
    history: "off",
    phase: { kind: "preparing" },
  };
}

const LOGIN_MESSAGES: Partial<Record<CommandError["kind"], string | null>> = {
  loginRequired: null,
  authFailed: "Usuário ou senha incorretos.",
  savedPasswordRejected: "A senha salva foi recusada. Digite a senha atual.",
  keyRejected:
    "O equipamento não aceitou esta chave. Confira o usuário e se a chave pública está cadastrada nele.",
};

/** Mensagem do login depois de uma falha; `undefined` = a falha não é de login. */
function loginMessage(error: CommandError): string | null | undefined {
  // Arquivo errado, senha da chave faltando…: o backend diz qual foi.
  if (error.kind === "invalidKey") {
    return `${error.message.charAt(0).toUpperCase()}${error.message.slice(1)}.`;
  }
  return LOGIN_MESSAGES[error.kind];
}

export function sshReducer(state: SshState, action: SshAction): SshState {
  switch (action.type) {
    case "prepare":
      return { ...state, naming: null, phase: { kind: "preparing" } };
    case "prepared": {
      const { info } = action;
      return {
        ...state,
        address: info.address,
        port: info.port,
        description: info.description,
        username: info.suggestedUsername ?? state.username,
        keyPath: info.credential?.keyPath ?? null,
        credential: info.credential,
        legacy: info.legacyAlgorithms,
        phase: info.needsLogin
          ? { kind: "login", error: null }
          : { kind: "connecting", hostKey: null },
      };
    }
    case "connect":
      return {
        ...state,
        username: action.username ?? state.username,
        keyPath: action.keyPath === undefined ? state.keyPath : action.keyPath,
        legacy: action.legacy ?? state.legacy,
        description: action.replace ? null : state.description,
        naming: null,
        history: "off",
        phase: { kind: "connecting", hostKey: null },
      };
    case "loginCancelled":
      return state.phase.kind === "login" ? { ...state, phase: { kind: "cancelled" } } : state;
    case "hostKeyPrompt":
      return state.phase.kind === "connecting"
        ? { ...state, phase: { kind: "connecting", hostKey: action.question } }
        : state;
    case "legacyPrompt":
      return state.phase.kind === "connecting"
        ? { ...state, phase: { kind: "connecting", hostKey: null, legacyAsk: action.question } }
        : state;
    case "hostKeyClosed":
      return state.phase.kind === "connecting" &&
        (state.phase.hostKey?.promptId === action.promptId ||
          state.phase.legacyAsk?.promptId === action.promptId)
        ? { ...state, phase: { kind: "connecting", hostKey: null } }
        : state;
    case "opened":
      if (state.phase.kind !== "connecting") return state;
      return {
        ...state,
        address: action.info.address,
        port: action.info.port,
        description: action.info.description ?? state.description,
        hostId: action.info.hostId,
        phase: { kind: "connected" },
      };
    case "failed": {
      const { error } = action;
      const message = loginMessage(error);
      if (message !== undefined) {
        return { ...state, phase: { kind: "login", error: message } };
      }
      return {
        ...state,
        phase: {
          kind: "failed",
          error,
          blocked: error.kind === "hostKeyChanged",
          offerLegacy: error.kind === "noCommonAlgorithm" && !state.legacy,
        },
      };
    }
    case "nameDetected":
      return { ...state, description: action.name, naming: null };
    case "nameNeeded":
      return { ...state, naming: { kind: "ask", suggestion: action.suggestion } };
    case "nameDiffers":
      return {
        ...state,
        naming: { kind: "differs", saved: action.saved, detected: action.detected },
      };
    case "namingDone":
      return { ...state, description: action.name ?? state.description, naming: null };
    case "historyStatus":
      return { ...state, history: action.status };
    case "exited":
      if (state.phase.kind !== "connected" && state.phase.kind !== "connecting") return state;
      return {
        ...state,
        history: "off",
        phase: { kind: "ended", lost: action.info.connectionLost, code: action.info.code },
      };
  }
}

/** A aba precisa da atenção do usuário (login ou host key esperando). */
export function needsAttention(phase: SshPhase): boolean {
  return (
    phase.kind === "login" ||
    (phase.kind === "connecting" && (phase.hostKey !== null || !!phase.legacyAsk))
  );
}

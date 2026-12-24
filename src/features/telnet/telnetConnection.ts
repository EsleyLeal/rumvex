import type { CommandError } from "../../ipc/error";
import type { HistoryStatus } from "../../ipc/history";
import type { ExitInfo } from "../../ipc/session";
import type { OpenedTelnet, TelnetEvent } from "../../ipc/telnet";
import type { NamingHint } from "../ssh/sshConnection";

export const TELNET_PORT = 23;

export type TelnetPhase =
  | { kind: "connecting" }
  | { kind: "connected" }
  | { kind: "failed"; error: CommandError }
  | { kind: "ended"; lost: boolean };

/** Estado de uma aba Telnet. O login acontece no terminal: nada dele passa por aqui. */
export interface TelnetState {
  address: string;
  port: number | null;
  description: string | null;
  hostId: number | null;
  /** Sessão ligada ao terminal (para digitar um login salvo). */
  sessionId: number | null;
  naming: NamingHint | null;
  /** A faixa de nome já apareceu nesta conexão: não insistir. */
  asked: boolean;
  /** Histórico de sessão desta conexão (sinal na aba). */
  history: HistoryStatus;
  phase: TelnetPhase;
}

export type TelnetAction =
  | { type: "connect" }
  | { type: "opened"; info: OpenedTelnet }
  | { type: "failed"; error: CommandError }
  | { type: "exited"; info: ExitInfo }
  /** Respondeu à faixa: com o nome novo, ou `null` para deixar como está. */
  | { type: "namingDone"; name: string | null }
  /** Passou o tempo do login e nenhum nome foi reconhecido no prompt. */
  | { type: "nameTimeout" }
  | TelnetEvent;

export function initialTelnetState(address: string, port?: number): TelnetState {
  return {
    address,
    port: port ?? null,
    description: null,
    hostId: null,
    sessionId: null,
    naming: null,
    asked: false,
    history: "off",
    phase: { kind: "connecting" },
  };
}

export function telnetReducer(state: TelnetState, action: TelnetAction): TelnetState {
  switch (action.type) {
    case "connect":
      return {
        ...state,
        sessionId: null,
        naming: null,
        asked: false,
        history: "off",
        phase: { kind: "connecting" },
      };
    case "opened":
      return {
        ...state,
        address: action.info.address,
        port: action.info.port,
        description: action.info.description ?? state.description,
        hostId: action.info.hostId,
        sessionId: action.info.sessionId,
        phase: { kind: "connected" },
      };
    case "failed":
      return { ...state, sessionId: null, phase: { kind: "failed", error: action.error } };
    case "exited":
      return {
        ...state,
        sessionId: null,
        history: "off",
        phase: { kind: "ended", lost: action.info.connectionLost },
      };
    case "nameDetected":
      return { ...state, description: action.name, naming: null };
    case "nameNeeded":
      return { ...state, naming: { kind: "ask", suggestion: action.suggestion }, asked: true };
    case "nameTimeout":
      return state.phase.kind === "connected" &&
        state.hostId !== null &&
        state.description === null &&
        !state.asked
        ? { ...state, naming: { kind: "ask", suggestion: null }, asked: true }
        : state;
    case "nameDiffers":
      return {
        ...state,
        naming: { kind: "differs", saved: action.saved, detected: action.detected },
      };
    case "historyStatus":
      return { ...state, history: action.status };
    case "namingDone":
      return { ...state, description: action.name ?? state.description, naming: null };
  }
}

import type { CommandError } from "../../ipc/error";
import type { ExitInfo } from "../../ipc/session";

/** Fase de uma aba serial. Sem login, nome ou histórico: o console é cru. */
export type SerialPhase =
  | { kind: "connecting" }
  | { kind: "connected" }
  | { kind: "failed"; error: CommandError }
  | { kind: "ended"; lost: boolean };

export interface SerialState {
  path: string;
  baud: number;
  sessionId: number | null;
  phase: SerialPhase;
}

export type SerialAction =
  | { type: "connect" }
  | { type: "opened"; sessionId: number }
  | { type: "failed"; error: CommandError }
  | { type: "exited"; info: ExitInfo };

export function initialSerialState(path: string, baud: number): SerialState {
  return { path, baud, sessionId: null, phase: { kind: "connecting" } };
}

export function serialReducer(state: SerialState, action: SerialAction): SerialState {
  switch (action.type) {
    case "connect":
      return { ...state, sessionId: null, phase: { kind: "connecting" } };
    case "opened":
      return { ...state, sessionId: action.sessionId, phase: { kind: "connected" } };
    case "failed":
      return { ...state, sessionId: null, phase: { kind: "failed", error: action.error } };
    case "exited":
      return {
        ...state,
        sessionId: null,
        phase: { kind: "ended", lost: action.info.connectionLost },
      };
  }
}

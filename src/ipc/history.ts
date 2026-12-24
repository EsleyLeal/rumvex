import { invoke } from "@tauri-apps/api/core";

/** Espelha `HistoryStatusInfo`. `waiting` = ligado, esperando o prompt do equipamento (Telnet). */
export type HistoryStatus = "off" | "waiting" | "recording" | "failed";

/** Espelha `HistorySessionInfo`: uma sessão guardada. */
export interface HistorySession {
  id: number;
  /** Segundos desde 1970 (UTC). */
  startedAt: number;
  endedAt: number;
  /** Espaço em disco. */
  bytes: number;
  /** `interrupted` = o app fechou no meio: pode faltar o final. */
  state: "open" | "ended" | "interrupted";
}

/** Espelha `HostHistory`. */
export interface HostHistory {
  enabled: boolean;
  sessions: HistorySession[];
}

/** Espelha `HistoryPageInfo`: uma parte do texto de uma sessão. */
export interface HistoryPage {
  /** Uma linha por linha do terminal: `<segundos desde 1970>\t<texto>\n`. */
  text: string;
  /** Próxima parte, para pedir em seguida. */
  next: number | null;
  /** Falta o meio da sessão antes desta parte (sessão grande demais). */
  gap: boolean;
  /** Arquivo cortado ou alterado: `text` tem só o que foi conferido. */
  damaged: boolean;
}

/** Situação e sessões guardadas de um equipamento, da mais nova para a mais antiga. */
export function getHistory(hostId: number): Promise<HostHistory> {
  return invoke<HostHistory>("history_list", { hostId });
}

/** Liga ou desliga. Vale na hora para as sessões já abertas. */
export function setHistoryEnabled(hostId: number, enabled: boolean): Promise<void> {
  return invoke<void>("history_set_enabled", { hostId, enabled });
}

/** Lê uma parte do texto (`null` = a primeira). */
export function readHistory(id: number, part: number | null): Promise<HistoryPage> {
  return invoke<HistoryPage>("history_read", { id, part });
}

export function deleteHistory(id: number): Promise<void> {
  return invoke<void>("history_delete", { id });
}

/** Apaga as sessões guardadas do equipamento, menos as que estão sendo guardadas agora. */
export function deleteAllHistory(hostId: number): Promise<void> {
  return invoke<void>("history_delete_all", { hostId });
}

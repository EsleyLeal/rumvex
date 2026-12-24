import type { HistoryStatus } from "../../ipc/history";
import type { ShellKind } from "../../ipc/session";
import { formatTarget } from "../ssh/target";

/** O que a aba abre. */
export type TabTarget =
  | { kind: "local"; shell: ShellKind }
  | { kind: "ssh"; address: string; port?: number }
  /** Texto puro: a barra de abas mostra o aviso. */
  | { kind: "telnet"; address: string; port?: number }
  /** Console serial (texto puro, por cabo; sem rede). Não aparece na árvore de sessões. */
  | { kind: "serial"; path: string; baud: number };

export interface Tab {
  /** Id local da aba (não é o id da sessão no backend). */
  id: number;
  target: TabTarget;
  title: string;
  /** Algoritmos legados ligados nesta conexão SSH (aviso na aba). */
  legacy: boolean;
  /** Login ou host key esperando resposta. */
  attention: boolean;
  /** Histórico de sessão: um sinal discreto, para ninguém ser gravado sem saber. */
  history: HistoryStatus;
}

export interface TabsState {
  tabs: Tab[];
  activeId: number | null;
  nextId: number;
}

export type TabsAction =
  | { type: "open"; target: TabTarget }
  | { type: "close"; id: number }
  /** Fechar várias (outras / todas): a ativa passa para a que sobrar mais perto. */
  | { type: "closeMany"; ids: number[] }
  | { type: "activate"; id: number }
  /** Arrastou a aba `id` para antes ou depois da aba `target`. */
  | { type: "move"; id: number; target: number; where: "before" | "after" }
  | {
      type: "update";
      id: number;
      title?: string;
      legacy?: boolean;
      attention?: boolean;
      history?: HistoryStatus;
    }
  /**
   * Mesma aba, outro protocolo (ex.: Telnet recusado → SSH). Vai para a porta padrão do novo
   * protocolo: a porta antiga era a do outro.
   */
  | { type: "switchProtocol"; id: number; protocol: "ssh" | "telnet" };

const SHELL_LABEL: Record<ShellKind, string> = {
  powershell: "PowerShell",
  cmd: "cmd",
  wsl: "Linux",
  system: "Terminal",
};

/** Identifica a mesma conexão na aba e na árvore de sessões (protocolo, endereço e porta). */
export function sessionKey(protocol: "ssh" | "telnet", address: string, port?: number): string {
  return `${protocol}|${address.trim().toLowerCase()}|${port ?? (protocol === "telnet" ? 23 : 22)}`;
}

/** Chave da aba, ou `null` para shell local e serial (não aparecem na árvore). */
export function tabSessionKey(target: TabTarget): string | null {
  return target.kind === "local" || target.kind === "serial"
    ? null
    : sessionKey(target.kind, target.address, target.port);
}

/** Marca o arrastar de uma aba (só dentro do app; ver `main.tsx`). */
export const TAB_DRAG_TYPE = "application/x-rumvex-tab";

export const emptyTabs: TabsState = { tabs: [], activeId: null, nextId: 1 };

function initialTitle(target: TabTarget, id: number): string {
  if (target.kind === "local") return `${SHELL_LABEL[target.shell]} ${id}`;
  if (target.kind === "serial") return `${target.path} · ${target.baud}`;
  return formatTarget(target.address, target.port, target.kind === "telnet" ? 23 : 22);
}

export function tabsReducer(state: TabsState, action: TabsAction): TabsState {
  switch (action.type) {
    case "open": {
      const tab: Tab = {
        id: state.nextId,
        target: action.target,
        title: initialTitle(action.target, state.nextId),
        legacy: false,
        attention: false,
        history: "off",
      };
      return { tabs: [...state.tabs, tab], activeId: tab.id, nextId: state.nextId + 1 };
    }
    case "close": {
      const index = state.tabs.findIndex((tab) => tab.id === action.id);
      if (index === -1) return state;
      const tabs = state.tabs.filter((tab) => tab.id !== action.id);
      let activeId = state.activeId;
      if (activeId === action.id) {
        // Fechou a ativa: ativa a vizinha da esquerda (ou a nova primeira).
        activeId = tabs[Math.max(0, index - 1)]?.id ?? null;
      }
      return { ...state, tabs, activeId };
    }
    case "closeMany": {
      const closing = new Set(action.ids);
      const tabs = state.tabs.filter((tab) => !closing.has(tab.id));
      if (tabs.length === state.tabs.length) return state;
      let activeId = state.activeId;
      if (activeId !== null && closing.has(activeId)) {
        const index = state.tabs.findIndex((tab) => tab.id === activeId);
        // A sobrevivente mais próxima à esquerda; senão, a primeira.
        const left = state.tabs
          .slice(0, index)
          .reverse()
          .find((tab) => !closing.has(tab.id));
        activeId = left?.id ?? tabs[0]?.id ?? null;
      }
      return { ...state, tabs, activeId };
    }
    case "activate":
      return state.tabs.some((tab) => tab.id === action.id)
        ? { ...state, activeId: action.id }
        : state;
    case "move": {
      const moving = state.tabs.find((tab) => tab.id === action.id);
      if (!moving || action.id === action.target) return state;
      const tabs = state.tabs.filter((tab) => tab.id !== action.id);
      const at = tabs.findIndex((tab) => tab.id === action.target);
      if (at === -1) return state;
      tabs.splice(action.where === "before" ? at : at + 1, 0, moving);
      return { ...state, tabs };
    }
    case "switchProtocol": {
      const tab = state.tabs.find((t) => t.id === action.id);
      if (
        !tab ||
        (tab.target.kind !== "ssh" && tab.target.kind !== "telnet") ||
        tab.target.kind === action.protocol
      ) {
        return state;
      }
      const target: TabTarget = { kind: action.protocol, address: tab.target.address };
      const next: Tab = {
        ...tab,
        target,
        title: initialTitle(target, tab.id),
        legacy: false,
        attention: false,
        history: "off",
      };
      return { ...state, tabs: state.tabs.map((t) => (t.id === action.id ? next : t)) };
    }
    case "update": {
      const tab = state.tabs.find((t) => t.id === action.id);
      if (!tab) return state;
      const next: Tab = {
        ...tab,
        title: action.title ?? tab.title,
        legacy: action.legacy ?? tab.legacy,
        attention: action.attention ?? tab.attention,
        history: action.history ?? tab.history,
      };
      if (
        next.title === tab.title &&
        next.legacy === tab.legacy &&
        next.attention === tab.attention &&
        next.history === tab.history
      ) {
        return state;
      }
      return { ...state, tabs: state.tabs.map((t) => (t.id === action.id ? next : t)) };
    }
  }
}

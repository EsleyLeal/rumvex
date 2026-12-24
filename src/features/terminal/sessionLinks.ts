import { createContext } from "react";

import type { HostInfo } from "../../ipc/hosts";

/** Sessão salva com um IP que apareceu no terminal. */
export interface SavedMatch {
  host: HostInfo;
  /** Nome da pasta, se tiver. */
  folder: string | null;
}

/**
 * Liga o terminal às sessões salvas: IP na tela que é de uma sessão salva mostra o nome ao
 * passar o mouse e abre com duplo clique. Nada é guardado: a consulta é feita na hora.
 */
export interface SessionLinks {
  find: (ip: string) => SavedMatch[];
  open: (hosts: HostInfo[]) => void;
}

export const SessionLinksContext = createContext<SessionLinks | null>(null);

/** Índice endereço → sessões salvas (só os endereços que são IPv4). */
export function buildIndex(
  hosts: HostInfo[],
  folderName: (id: number | null) => string | null,
): Map<string, SavedMatch[]> {
  const index = new Map<string, SavedMatch[]>();
  for (const host of hosts) {
    const key = host.address.trim();
    const list = index.get(key) ?? [];
    list.push({ host, folder: folderName(host.folderId) });
    index.set(key, list);
  }
  return index;
}

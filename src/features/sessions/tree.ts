import type { CredentialInfo, FolderInfo, HostInfo, SessionsTree } from "../../ipc/hosts";
import { sshTitle } from "../ssh/target";

/** Host ou atalho dentro de uma pasta, na ordem em que aparece. */
export interface TreeItem {
  kind: "host" | "shortcut";
  host: HostInfo;
  position: number | null;
}

export interface FolderNode {
  folder: FolderInfo;
  folders: FolderNode[];
  hosts: HostInfo[];
  /** Hosts de outras pastas que também aparecem aqui. */
  shortcuts: HostInfo[];
  /** Hosts e atalhos juntos, na ordem da tela (arrastada, senão por nome). */
  items: TreeItem[];
}

export interface TreeView {
  /** Pastas na raiz. */
  folders: FolderNode[];
  /** Hosts fora de pasta. */
  hosts: HostInfo[];
}

const collator = new Intl.Collator("pt-BR", { numeric: true, sensitivity: "base" });

/** Rótulo do host na árvore: `IP · nome` (porta só se não for a padrão do protocolo). */
export function hostLabel(host: HostInfo): string {
  const defaultPort = host.protocol === "telnet" ? 23 : 22;
  return sshTitle(host.address, host.port, host.description, defaultPort);
}

/** Ordem arrastada primeiro (`null` vai para o fim); empate, por nome. */
const byPosition = (a: number | null, b: number | null) =>
  (a ?? Number.MAX_SAFE_INTEGER) - (b ?? Number.MAX_SAFE_INTEGER);
const byFolderName = (a: FolderNode, b: FolderNode) =>
  byPosition(a.folder.position, b.folder.position) ||
  collator.compare(a.folder.name, b.folder.name);
const byHostLabel = (a: HostInfo, b: HostInfo) =>
  byPosition(a.position, b.position) || collator.compare(hostLabel(a), hostLabel(b));
const byItem = (a: TreeItem, b: TreeItem) =>
  byPosition(a.position, b.position) || collator.compare(hostLabel(a.host), hostLabel(b.host));

/**
 * Monta a árvore a partir das listas planas. Pasta com pai inexistente (ou em ciclo) vai para
 * a raiz, e host com pasta inexistente também: nada some da tela por dado inconsistente.
 */
export function buildTree(tree: SessionsTree): TreeView {
  const nodes = new Map<number, FolderNode>();
  for (const folder of tree.folders) {
    nodes.set(folder.id, { folder, folders: [], hosts: [], shortcuts: [], items: [] });
  }

  /** O pai leva de volta à própria pasta? */
  const inCycle = (start: FolderInfo): boolean => {
    const seen = new Set<number>([start.id]);
    let parent = start.parentId;
    while (parent !== null) {
      if (seen.has(parent)) return true;
      seen.add(parent);
      parent = nodes.get(parent)?.folder.parentId ?? null;
    }
    return false;
  };

  const view: TreeView = { folders: [], hosts: [] };
  for (const node of nodes.values()) {
    const parent = node.folder.parentId === null ? undefined : nodes.get(node.folder.parentId);
    if (parent && !inCycle(node.folder)) parent.folders.push(node);
    else view.folders.push(node);
  }
  for (const host of tree.hosts) {
    const folder = host.folderId === null ? undefined : nodes.get(host.folderId);
    if (folder) {
      folder.hosts.push(host);
      folder.items.push({ kind: "host", host, position: host.position });
    } else {
      view.hosts.push(host);
    }
  }
  const byId = new Map(tree.hosts.map((host) => [host.id, host]));
  for (const link of tree.shortcuts) {
    const host = byId.get(link.hostId);
    const folder = nodes.get(link.folderId);
    if (host && folder && host.folderId !== link.folderId) {
      folder.shortcuts.push(host);
      folder.items.push({ kind: "shortcut", host, position: link.position });
    }
  }

  const sort = (node: {
    folders: FolderNode[];
    hosts: HostInfo[];
    shortcuts?: HostInfo[];
    items?: TreeItem[];
  }) => {
    node.folders.sort(byFolderName);
    node.hosts.sort(byHostLabel);
    node.shortcuts?.sort(byHostLabel);
    node.items?.sort(byItem);
    node.folders.forEach(sort);
  };
  sort(view);
  return view;
}

/** Minúsculas e sem acento: "cafe" acha "CAFÉ". */
const searchable = (text: string) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/**
 * Só o que bate com a busca, mantendo as pastas do caminho. Cada palavra precisa aparecer no IP,
 * no nome ou no caminho da pasta ("sub core" = os CORE da pasta Sub). Busca vazia = tudo.
 */
export function filterTree(view: TreeView, query: string): TreeView {
  const terms = searchable(query).split(/\s+/).filter(Boolean);
  if (terms.length === 0) return view;
  const matches = (text: string) => {
    const haystack = searchable(text);
    return terms.every((term) => haystack.includes(term));
  };
  const filterHosts = (hosts: HostInfo[], path: string) =>
    hosts.filter((host) => matches(`${path} ${hostLabel(host)} ${host.previousDescription ?? ""}`));
  const filterFolder = (node: FolderNode, parentPath: string): FolderNode | null => {
    const path = `${parentPath} ${node.folder.name}`;
    const folders = filterFolders(node.folders, path);
    const hosts = filterHosts(node.hosts, path);
    const shortcuts = filterHosts(node.shortcuts, path);
    if (folders.length === 0 && hosts.length === 0 && shortcuts.length === 0 && !matches(path)) {
      return null;
    }
    const kept = new Set([...hosts, ...shortcuts]);
    const items = node.items.filter((item) => kept.has(item.host));
    return { folder: node.folder, folders, hosts, shortcuts, items };
  };
  const filterFolders = (nodes: FolderNode[], path: string) =>
    nodes.map((node) => filterFolder(node, path)).filter((node) => node !== null);
  return { folders: filterFolders(view.folders, ""), hosts: filterHosts(view.hosts, "") };
}

/**
 * Host com a linha mais comprida (rótulo + recuo da pasta). O painel usa a largura dele, de toda
 * a árvore e não só do que está aberto: abrir uma pasta não muda a largura do terminal.
 */
export function widestHost(view: TreeView): { host: HostInfo; depth: number } | null {
  let widest: { host: HostInfo; depth: number } | null = null;
  let max = -1;
  const visit = (hosts: HostInfo[], folders: FolderNode[], depth: number) => {
    for (const host of hosts) {
      // Cada nível de recuo e o selo valem alguns caracteres.
      const size = hostLabel(host).length + depth * 2 + (host.protocol === "telnet" ? 7 : 0);
      if (size > max) {
        max = size;
        widest = { host, depth };
      }
    }
    for (const node of folders) visit(node.hosts, node.folders, depth + 1);
  };
  visit(view.hosts, view.folders, 0);
  return widest;
}

/** Últimos hosts acessados, do mais recente para o mais antigo. */
export function recentHosts(tree: SessionsTree, limit: number): HostInfo[] {
  return tree.hosts
    .filter((host) => host.lastUsedAt !== null)
    .sort((a, b) => (b.lastUsedAt ?? 0) - (a.lastUsedAt ?? 0) || a.id - b.id)
    .slice(0, limit);
}

/** "agora", "há 5 min", "há 3 h", "ontem", "há 12 dias" ou a data. `at` em segundos. */
export function timeAgo(at: number, nowMs: number): string {
  const minutes = Math.floor((nowMs / 1000 - at) / 60);
  if (minutes < 1) return "agora";
  if (minutes < 60) return `há ${minutes} min`;
  const date = new Date(at * 1000);
  const midnight = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((midnight(new Date(nowMs)) - midnight(date)) / 86_400_000);
  if (days <= 0) return `há ${Math.floor(minutes / 60)} h`;
  if (days === 1) return "ontem";
  if (days <= 30) return `há ${days} dias`;
  return date.toLocaleDateString("pt-BR");
}

/** Total de hosts na árvore. */
export function countHosts(view: TreeView): number {
  const inFolder = (node: FolderNode): number =>
    node.hosts.length + node.folders.reduce((sum, child) => sum + inFolder(child), 0);
  return view.hosts.length + view.folders.reduce((sum, node) => sum + inFolder(node), 0);
}

/** Hosts que usam a credencial. */
export function hostsUsingCredential(tree: SessionsTree, credentialId: number): HostInfo[] {
  return tree.hosts.filter((host) => host.credentialId === credentialId);
}

/**
 * Credencial que o login vai usar ao salvar a senha: a do host, se o usuário for o mesmo, ou
 * outra com esse usuário (o backend reaproveita). Serve para o aviso "vale para N hosts".
 */
export function credentialForLogin(
  tree: SessionsTree | null,
  hostCredential: CredentialInfo | null,
  username: string,
): { credential: CredentialInfo; hostCount: number; sameUsername: number } | null {
  const name = username.trim();
  if (name === "") return null;
  // Login por chave não recebe senha digitada (igual ao backend).
  const candidates =
    tree?.credentials.filter((c) => c.username === name && c.keyPath === null) ?? [];
  let credential: CredentialInfo | undefined;
  if (hostCredential?.username === name && hostCredential.keyPath === null)
    credential = hostCredential;
  else credential = mostRecentlyUsed(tree, candidates);
  if (!credential) return null;
  const hostCount = tree ? hostsUsingCredential(tree, credential.id).length : 0;
  return { credential, hostCount, sameUsername: Math.max(candidates.length, 1) };
}

/**
 * Mesmo critério do backend (`credential_by_username` no store): a credencial cujo host foi
 * usado por último; sem uso, a de menor id.
 */
function mostRecentlyUsed(
  tree: SessionsTree | null,
  candidates: CredentialInfo[],
): CredentialInfo | undefined {
  const lastUse = (id: number): number | null => {
    let max: number | null = null;
    for (const host of tree?.hosts ?? []) {
      if (host.credentialId === id && host.lastUsedAt !== null) {
        max = max === null ? host.lastUsedAt : Math.max(max, host.lastUsedAt);
      }
    }
    return max;
  };
  return [...candidates].sort((a, b) => {
    const ua = lastUse(a.id);
    const ub = lastUse(b.id);
    if (ua !== ub) {
      if (ua === null) return 1;
      if (ub === null) return -1;
      return ub - ua;
    }
    return a.id - b.id;
  })[0];
}

/** Caminho da pasta para listas de escolha: `POPs / Sub`. */
export function folderPaths(tree: SessionsTree): { id: number; path: string }[] {
  const byId = new Map(tree.folders.map((f) => [f.id, f]));
  const pathOf = (folder: FolderInfo): string => {
    const parts = [folder.name];
    const seen = new Set([folder.id]);
    let parent = folder.parentId === null ? undefined : byId.get(folder.parentId);
    while (parent && !seen.has(parent.id)) {
      parts.unshift(parent.name);
      seen.add(parent.id);
      parent = parent.parentId === null ? undefined : byId.get(parent.parentId);
    }
    return parts.join(" / ");
  };
  return tree.folders
    .map((folder) => ({ id: folder.id, path: pathOf(folder) }))
    .sort((a, b) => collator.compare(a.path, b.path));
}

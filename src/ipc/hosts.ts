import { invoke } from "@tauri-apps/api/core";

/** Espelha `FolderInfo` de `src-tauri/src/commands/hosts.rs`. */
export interface FolderInfo {
  id: number;
  name: string;
  parentId: number | null;
  /** Ordem entre as irmãs (arrastar); `null` = por nome, no fim. */
  position: number | null;
}

/** Espelha `CredentialInfo`. A senha nunca vem: só se há senha salva. */
export interface CredentialInfo {
  id: number;
  name: string;
  username: string;
  hasPassword: boolean;
  /** Há senha do `enable` salva. */
  hasEnable: boolean;
  /** Liberada para ser digitada em sessão Telnet (texto puro). */
  telnet: boolean;
  /** Comando digitado depois de entrar no Telnet (ex.: `show run`). */
  afterLogin: string | null;
  /** Grupo (ex.: "OLT"); `null` = sem grupo. */
  groupId: number | null;
  /** Entra no SSH com a chave privada deste arquivo. Só o caminho. */
  keyPath: string | null;
}

/** Grupo de credenciais (só organiza a lista). */
export interface CredentialGroupInfo {
  id: number;
  name: string;
}

/** Espelha `HostInfo`. */
export interface HostInfo {
  id: number;
  address: string;
  port: number;
  protocol: "ssh" | "telnet";
  credentialId: number | null;
  folderId: number | null;
  description: string | null;
  /** `manual` = digitada (nunca sobrescrita); `prompt` = detectada. */
  descriptionSource: "manual" | "prompt" | null;
  /** Segundos desde 1970 (UTC). */
  lastUsedAt: number | null;
  legacyAlgorithms: boolean;
  /** Nome que este endereço tinha antes (equipamento trocado ou renomeado). */
  previousDescription: string | null;
  /** Ordem dentro da pasta (arrastar); `null` = por nome, no fim. */
  position: number | null;
}

/** Espelha `SessionsTree`. */
export interface SessionsTree {
  folders: FolderInfo[];
  hosts: HostInfo[];
  credentials: CredentialInfo[];
  credentialGroups: CredentialGroupInfo[];
  /** Hosts que também aparecem em outra pasta. */
  shortcuts: ShortcutInfo[];
}

/** O host `hostId` também aparece na pasta `folderId`. */
export interface ShortcutInfo {
  folderId: number;
  hostId: number;
  position: number | null;
}

/** Item da árvore numa ordem nova (arrastar). Atalho = id do host. */
export type OrderItem = { kind: "folder" | "host" | "shortcut"; id: number };

/** Grava a ordem dos itens de uma pasta (`null` = raiz). */
export function reorderTree(parentId: number | null, items: OrderItem[]): Promise<void> {
  return invoke<void>("tree_reorder", { parentId, items });
}

/** Faz o host aparecer também na pasta (atalho). */
export function addShortcut(folderId: number, hostId: number): Promise<void> {
  return invoke<void>("host_shortcut_add", { folderId, hostId });
}

/** Tira o atalho; o host continua na pasta dele. */
export function removeShortcut(folderId: number, hostId: number): Promise<void> {
  return invoke<void>("host_shortcut_remove", { folderId, hostId });
}

/** Resultado de "Roteadores públicos". */
export interface PublicRoutersInfo {
  folderId: number;
  created: number;
  existing: number;
  shortcuts: number;
}

/** Cria (ou completa) a pasta TROUBLESHOOTING DESTINO com os roteadores públicos. */
export function addPublicRouters(): Promise<PublicRoutersInfo> {
  return invoke<PublicRoutersInfo>("public_routers_add");
}

export function getSessionsTree(): Promise<SessionsTree> {
  return invoke<SessionsTree>("sessions_tree");
}

export function createFolder(name: string, parentId: number | null = null): Promise<FolderInfo> {
  return invoke<FolderInfo>("folder_create", { name, parentId });
}

export function renameFolder(id: number, name: string): Promise<void> {
  return invoke<void>("folder_rename", { id, name });
}

/** Só apaga pasta vazia (erro `conflict` se tiver conteúdo). */
export function deleteFolder(id: number): Promise<void> {
  return invoke<void>("folder_delete", { id });
}

/** Description digitada (`null` limpa). Passa a ser manual: a detecção não a troca mais. */
export function setHostDescription(id: number, description: string | null): Promise<void> {
  return invoke<void>("host_set_description", { id, description });
}

export function moveHost(id: number, folderId: number | null): Promise<void> {
  return invoke<void>("host_move", { id, folderId });
}

export function setHostCredential(id: number, credentialId: number | null): Promise<void> {
  return invoke<void>("host_set_credential", { id, credentialId });
}

export function setHostLegacyAlgorithms(id: number, enabled: boolean): Promise<void> {
  return invoke<void>("host_set_legacy_algorithms", { id, enabled });
}

/** Apaga o host (a credencial compartilhada e a host key continuam). */
export function deleteHost(id: number): Promise<void> {
  return invoke<void>("host_delete", { id });
}

export function updateCredential(id: number, name: string, username: string): Promise<void> {
  return invoke<void>("credential_update", { id, name, username });
}

/** Login novo, sem conectar. Senha `null` = não salvar. As senhas vão direto para o cofre. */
export interface NewCredential {
  name: string;
  username: string;
  password: string | null;
  enable: string | null;
  /** Comando digitado depois de entrar (ex.: `show run`); `null` = nenhum. */
  afterLogin?: string | null;
  /** Grupo do login; `null` = sem grupo. */
  groupId?: number | null;
}

export function createCredential(request: NewCredential): Promise<CredentialInfo> {
  return invoke<CredentialInfo>("credential_create", { request });
}

/** Define ou troca a senha de login ou a do `enable` (vale para todos os hosts da credencial). */
export function setCredentialSecret(
  id: number,
  kind: "password" | "enable",
  value: string,
): Promise<void> {
  return invoke<void>("credential_set_secret", { id, kind, value });
}

/** Libera (ou não) a credencial para ser digitada em sessão Telnet, em texto puro. */
export function setCredentialTelnet(id: number, enabled: boolean): Promise<void> {
  return invoke<void>("credential_set_telnet", { id, enabled });
}

/** Comando digitado depois de entrar no Telnet; `null` apaga. */
export function setCredentialAfterLogin(id: number, command: string | null): Promise<void> {
  return invoke<void>("credential_set_after_login", { id, command });
}

export function createCredentialGroup(name: string): Promise<CredentialGroupInfo> {
  return invoke<CredentialGroupInfo>("credential_group_create", { name });
}

export function renameCredentialGroup(id: number, name: string): Promise<void> {
  return invoke<void>("credential_group_rename", { id, name });
}

/** Apaga o grupo; os logins dele ficam sem grupo. */
export function deleteCredentialGroup(id: number): Promise<void> {
  return invoke<void>("credential_group_delete", { id });
}

/** Põe o login num grupo (`null` = sem grupo). */
export function setCredentialGroup(id: number, groupId: number | null): Promise<void> {
  return invoke<void>("credential_set_group", { id, groupId });
}

/**
 * Copia o login (mesmo usuário e senhas) com outro nome, grupo e comando. As senhas são copiadas
 * no backend, de cofre para cofre: nunca passam por aqui.
 */
export function duplicateCredential(
  id: number,
  name: string,
  groupId: number | null,
  afterLogin: string | null,
): Promise<CredentialInfo> {
  return invoke<CredentialInfo>("credential_duplicate", { id, name, groupId, afterLogin });
}

/** Apaga a credencial e as senhas dela; os hosts que a usavam ficam sem login. */
export function deleteCredential(id: number): Promise<void> {
  return invoke<void>("credential_delete", { id });
}

/** Arquivo de credenciais gerado em Downloads. */
export interface CredentialsExportInfo {
  fileName: string;
  credentials: number;
}

/**
 * Exporta as credenciais escolhidas, com as senhas, num arquivo cifrado com `filePassword`.
 * As senhas vão do cofre direto para o arquivo, sem passar por aqui.
 */
export function exportCredentials(
  ids: number[],
  filePassword: string,
): Promise<CredentialsExportInfo> {
  return invoke<CredentialsExportInfo>("credentials_export", { ids, filePassword });
}

/** Resultado da importação (só nomes). */
export interface CredentialsImportInfo {
  created: string[];
  /** Já existiam aqui com o mesmo nome: ficaram como estavam. */
  existing: string[];
  invalid: string[];
}

/** Importa o conteúdo de um arquivo `.npcred` escolhido pelo usuário. */
export function importCredentials(
  data: Uint8Array,
  filePassword: string,
): Promise<CredentialsImportInfo> {
  return invoke<CredentialsImportInfo>("credentials_import", {
    data: Array.from(data),
    filePassword,
  });
}

export function forgetCredentialEnable(id: number): Promise<void> {
  return invoke<void>("credential_forget_enable", { id });
}

/** Apaga a senha salva: os hosts da credencial voltam a pedir login. */
export function forgetCredentialPassword(id: number): Promise<void> {
  return invoke<void>("credential_forget_password", { id });
}

/** Esquece a host key e desliga a senha salva do host: a próxima conexão pergunta tudo. */
export function forgetHostKey(address: string, port: number): Promise<void> {
  return invoke<void>("host_key_forget", { address, port });
}

/** Espelha `ImportInfo`: prévia ou resultado da importação. */
export interface ImportInfo {
  /** Hosts novos. */
  created: number;
  /** Quantos dos novos são Telnet. */
  telnet: number;
  /** Já cadastrados: ficam como estão. */
  existing: number;
  foldersCreated: number;
  /** Atalhos novos. */
  shortcuts: number;
  /** Linhas do arquivo que não entram. */
  issues: { line: number; reason: string }[];
}

/** O que o CSV mudaria, sem gravar. Recebe o conteúdo do arquivo, não o caminho. */
export function previewHostsImport(csv: string): Promise<ImportInfo> {
  return invoke<ImportInfo>("hosts_import_preview", { csv });
}

/** Importa os hosts do CSV. Host já salvo não muda. */
export function importHosts(csv: string): Promise<ImportInfo> {
  return invoke<ImportInfo>("hosts_import", { csv });
}

/** Espelha `ExportInfo`. O arquivo vai para a pasta Downloads. */
export interface ExportInfo {
  fileName: string;
  hosts: number;
}

/**
 * Exporta todos os hosts para Downloads num arquivo `.npsess` **criptografado** com a senha do
 * arquivo. Vai só pasta, nome, IP, porta e protocolo: **sem** usuário, senha ou host key.
 */
export function exportHosts(filePassword: string): Promise<ExportInfo> {
  return invoke<ExportInfo>("hosts_export", { filePassword });
}

/**
 * Igual ao teto do backend (`MAX_SESSIONS_FILE`): o CSV de 1 MB mais o cabeçalho da cifra (55
 * bytes) e a etiqueta de autenticação (16).
 */
export const MAX_SESSIONS_FILE_BYTES = 1024 * 1024 + 55 + 16;

/**
 * Abre um arquivo `.npsess` com a senha do arquivo e devolve o CSV de dentro, que segue para
 * `previewHostsImport` e `importHosts`. Senha errada e arquivo alterado dão o mesmo erro.
 */
export function openHostsFile(data: Uint8Array, filePassword: string): Promise<string> {
  return invoke<string>("hosts_file_open", { data: Array.from(data), filePassword });
}

/** Resposta ao evento `nameDiffers`: usar o nome do prompt ou manter o salvo. */
export function resolveHostName(id: number, name: string, accept: boolean): Promise<void> {
  return invoke<void>("host_resolve_name", { id, name, accept });
}

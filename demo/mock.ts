import type { Channel } from "@tauri-apps/api/core";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";

import { version } from "../package.json";
import type { CommandError } from "../src/ipc/error";
import type { CredentialInfo, FolderInfo, HostInfo, SessionsTree } from "../src/ipc/hosts";
import type { MacInfo } from "../src/ipc/mac";
import type { ExitInfo } from "../src/ipc/session";
import type { OpenedSsh, SshPrepared } from "../src/ipc/ssh";
import { DEVICES, LOCAL } from "./devices";
import { DemoShell } from "./shell";

const credential: CredentialInfo = {
  id: 1,
  name: "Laboratório",
  username: "demo",
  hasPassword: true,
  hasEnable: false,
  telnet: true,
  afterLogin: null,
  groupId: null,
  keyPath: null,
};

const folder = (id: number, name: string, parentId: number | null): FolderInfo => ({
  id,
  name,
  parentId,
  position: id,
});

const host = (
  id: number,
  address: string,
  description: string,
  folderId: number,
  minutesAgo: number,
  protocol: "ssh" | "telnet" = "ssh",
): HostInfo => ({
  id,
  address,
  port: protocol === "ssh" ? 22 : 23,
  protocol,
  credentialId: credential.id,
  folderId,
  description,
  descriptionSource: "prompt",
  lastUsedAt: Math.floor(Date.now() / 1000) - minutesAgo * 60,
  legacyAlgorithms: false,
  previousDescription: null,
  position: id,
});

const tree: SessionsTree = {
  folders: [
    folder(1, "LABORATÓRIO", null),
    folder(2, "NÚCLEO", 1),
    folder(3, "ACESSO", 1),
    folder(4, "SERVIDORES", 1),
  ],
  hosts: [
    host(1, "192.0.2.1", "CORE-LAB-01", 2, 3),
    host(2, "192.0.2.11", "RTR-LAB-01", 2, 12),
    host(3, "192.0.2.12", "RTR-LAB-02", 2, 47),
    host(4, "198.51.100.21", "SW-LAB-01", 3, 190, "telnet"),
    host(5, "198.51.100.10", "LAB-SSH-01", 4, 1500),
  ],
  credentials: [credential],
  credentialGroups: [],
  shortcuts: [],
};

/** Prefixos usados em `devices.ts` (lista pública do IEEE). */
const VENDORS: Record<string, string> = {
  "001b54": "Cisco Systems, Inc",
  "00e0fc": "HUAWEI TECHNOLOGIES CO.,LTD",
  "000496": "Extreme Networks, Inc.",
  "00005e": "ICANN, IANA Department",
  cc2de0: "Routerboard.com",
};

function lookupMac(mac: string): MacInfo {
  const hex = mac.toLowerCase().replace(/[^0-9a-f]/g, "");
  const vrrp = hex.startsWith("00005e0001");
  return {
    mac: hex.match(/../g)?.join(":") ?? mac,
    kind: "universal",
    vendor: VENDORS[hex.slice(0, 6)] ?? null,
    note: vrrp ? `IP virtual VRRP (IPv4), grupo ${parseInt(hex.slice(10), 16)}` : null,
  };
}

function fail(kind: CommandError["kind"], message: string): never {
  const error: CommandError = { kind, message };
  throw error;
}

const unavailable = () =>
  fail("unsupported", "Isto só funciona no Rumvex instalado. Aqui é uma demonstração.");

/** Só os equipamentos da lista: ninguém deve digitar endereço ou senha de verdade aqui. */
function findHost(address: string, protocol: HostInfo["protocol"]): HostInfo {
  return (
    tree.hosts.find((h) => h.address === address && h.protocol === protocol) ??
    fail("unreachable", "Demonstração: escolha um dos equipamentos da lista à esquerda.")
  );
}

const sessions = new Map<number, DemoShell>();
let nextSession = 1;

interface OpenArgs {
  request?: { address: string };
  onOutput: Channel<ArrayBuffer>;
  onExit: Channel<ExitInfo>;
}

function open(args: OpenArgs, device = LOCAL, askLogin = false): number {
  const id = nextSession++;
  const encoder = new TextEncoder();
  const shell = new DemoShell(device, {
    output: (text) => args.onOutput.onmessage(encoder.encode(text).buffer),
    exit: () => {
      sessions.delete(id);
      args.onExit.onmessage({ code: 0, connectionLost: false });
    },
  });
  sessions.set(id, shell);
  // Depois de a promessa resolver, como no backend de verdade.
  setTimeout(() => shell.start(askLogin), 60);
  return id;
}

function openHost(args: OpenArgs, protocol: HostInfo["protocol"]): OpenedSsh {
  const target = findHost(args.request?.address ?? "", protocol);
  const device = DEVICES[target.address] ?? unavailable();
  return {
    sessionId: open(args, device, protocol === "telnet"),
    address: target.address,
    port: target.port,
    hostId: target.id,
    description: target.description,
    saveFailed: false,
  };
}

function prepare(address: string): SshPrepared {
  const target = findHost(address, "ssh");
  return {
    address: target.address,
    port: target.port,
    hostId: target.id,
    description: target.description,
    credential,
    needsLogin: false,
    suggestedUsername: credential.username,
    legacyAlgorithms: false,
  };
}

let targetTaken = false;

/** Responde aos comandos IPC. O que grava, exporta ou sai para a rede é recusado. */
export function handle(command: string, payload: unknown): unknown {
  const args = payload as {
    address: string;
    id: number;
    sessionId: number;
    data: string;
    mac: string;
  };
  switch (command) {
    case "app_info":
      return { name: "Rumvex", version, coreVersion: version };
    case "sessions_tree":
      return structuredClone(tree);
    case "window_target":
      // Abre já conectada num equipamento (uma vez), sem a abertura nem a aba local.
      if (targetTaken) return null;
      targetTaken = true;
      return { protocol: "ssh", address: "192.0.2.11", port: 22 };
    case "ssh_prepare":
      return prepare(args.address);
    case "session_open_ssh":
      return openHost(payload as OpenArgs, "ssh");
    case "session_open_telnet":
      return openHost(payload as OpenArgs, "telnet");
    case "session_open_local":
      return open(payload as OpenArgs);
    case "session_send_login":
      sessions.get(args.sessionId)?.input("demo\r");
      return null;
    case "session_write":
      sessions.get(args.id)?.input(args.data);
      return null;
    case "session_close":
      sessions.get(args.id)?.close();
      sessions.delete(args.id);
      return null;
    case "session_resize":
      return null;
    // Demonstração: nada é guardado.
    case "ssh_key_files":
      return ["C:\\Users\\demo\\.ssh\\id_ed25519"];
    case "history_list":
      return { enabled: false, sessions: [] };
    case "mac_lookup":
      return lookupMac(args.mac);
    case "update_check":
      return null;
    default:
      return unavailable();
  }
}

export function installMock() {
  // Rótulo de janela extra: não procura atualização e abre direto em `window_target`.
  mockWindows("win-demo");
  mockIPC(handle as Parameters<typeof mockIPC>[0]);
}

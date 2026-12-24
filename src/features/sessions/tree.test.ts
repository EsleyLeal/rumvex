import { describe, expect, it } from "vitest";

import type { CredentialInfo, FolderInfo, HostInfo, SessionsTree } from "../../ipc/hosts";
import {
  buildTree,
  countHosts,
  credentialForLogin,
  filterTree,
  folderPaths,
  hostLabel,
  recentHosts,
  timeAgo,
  widestHost,
} from "./tree";

const pasta = (id: number, name: string, parentId: number | null = null): FolderInfo => ({
  id,
  name,
  parentId,
  position: null,
});

function host(id: number, address: string, extra: Partial<HostInfo> = {}): HostInfo {
  return {
    id,
    address,
    port: 22,
    protocol: "ssh",
    credentialId: null,
    folderId: null,
    description: null,
    descriptionSource: null,
    lastUsedAt: null,
    legacyAlgorithms: false,
    previousDescription: null,
    position: null,
    ...extra,
  };
}

const cred = (id: number, username: string): CredentialInfo => ({
  id,
  name: username,
  username,
  hasPassword: true,
  keyPath: null,
  hasEnable: false,
  telnet: false,
  afterLogin: null,
  groupId: null,
});

const arvore = (partes: Partial<SessionsTree>): SessionsTree => ({
  folders: [],
  hosts: [],
  credentials: [],
  credentialGroups: [],
  shortcuts: [],
  ...partes,
});

describe("buildTree", () => {
  it("aninha pastas e hosts e ordena por nome (números em ordem natural)", () => {
    const view = buildTree(
      arvore({
        folders: [pasta(1, "POPs"), pasta(2, "Sub", 1), pasta(3, "Clientes")],
        hosts: [
          host(1, "198.51.100.110", { folderId: 2 }),
          host(2, "198.51.100.109", { folderId: 2 }),
          host(3, "198.51.100.101"),
        ],
      }),
    );
    expect(view.folders.map((n) => n.folder.name)).toEqual(["Clientes", "POPs"]);
    const sub = view.folders[1]?.folders[0];
    expect(sub?.folder.name).toBe("Sub");
    expect(sub?.hosts.map((h) => h.address)).toEqual(["198.51.100.109", "198.51.100.110"]);
    expect(view.hosts.map((h) => h.id)).toEqual([3]);
  });

  it("pasta órfã, pasta em ciclo e host sem pasta válida vão para a raiz", () => {
    const view = buildTree(
      arvore({
        folders: [pasta(1, "A", 2), pasta(2, "B", 1), pasta(3, "Órfã", 99)],
        hosts: [host(1, "198.51.100.101", { folderId: 42 })],
      }),
    );
    const nomes = view.folders.map((n) => n.folder.name).sort();
    expect(nomes).toEqual(["A", "B", "Órfã"]);
    expect(view.hosts).toHaveLength(1);
  });
});

describe("filterTree", () => {
  const view = buildTree(
    arvore({
      folders: [pasta(1, "AA"), pasta(2, "SÃO DOIS", 1), pasta(3, "BB"), pasta(4, "VAZIA", 3)],
      hosts: [
        host(1, "192.0.2.1", { folderId: 2, description: "CORE-LAB-01" }),
        host(2, "192.0.2.2", { folderId: 2, description: "RTR-LAB-02" }),
        host(3, "198.51.100.3", { folderId: 3, description: "CORE-LAB-02" }),
        host(4, "203.0.113.4"),
      ],
    }),
  );
  const ids = (query: string) => {
    const found = filterTree(view, query);
    const all: number[] = found.hosts.map((h) => h.id);
    const visit = (nodes: typeof found.folders) => {
      for (const node of nodes) {
        all.push(...node.hosts.map((h) => h.id));
        visit(node.folders);
      }
    };
    visit(found.folders);
    return all.sort();
  };

  it("acha por nome, IP e pasta, sem acento nem maiúscula", () => {
    expect(ids("core")).toEqual([1, 3]);
    expect(ids("192.0.2.2")).toEqual([2]);
    expect(ids("sao dois")).toEqual([1, 2]);
    expect(ids("sao CORE")).toEqual([1]);
    expect(ids("203.0")).toEqual([4]);
    expect(ids("nada")).toEqual([]);
  });

  it("mantém só as pastas do caminho e acha pasta vazia pelo nome", () => {
    const found = filterTree(view, "192.0.2.1");
    expect(found.folders.map((n) => n.folder.name)).toEqual(["AA"]);
    expect(found.folders[0]?.folders[0]?.hosts).toHaveLength(1);
    expect(filterTree(view, "vazia").folders[0]?.folders[0]?.folder.name).toBe("VAZIA");
  });

  it("busca vazia mostra tudo; a contagem inclui subpastas", () => {
    expect(filterTree(view, "  ")).toBe(view);
    expect(countHosts(view)).toBe(4);
    expect(countHosts(filterTree(view, "core"))).toBe(2);
  });
});

describe("recentes e nome anterior", () => {
  it("ordena pelo último acesso e ignora quem nunca foi acessado", () => {
    const tree = arvore({
      hosts: [
        host(1, "192.0.2.1", { lastUsedAt: 100 }),
        host(2, "192.0.2.2"),
        host(3, "192.0.2.3", { lastUsedAt: 300 }),
        host(4, "192.0.2.4", { lastUsedAt: 200 }),
      ],
    });
    expect(recentHosts(tree, 2).map((h) => h.id)).toEqual([3, 4]);
  });

  it("mostra há quanto tempo foi o acesso", () => {
    const now = new Date(2026, 11, 17, 10, 0).getTime();
    const ago = (...date: [number, number, number, number, number]) =>
      timeAgo(new Date(...date).getTime() / 1000, now);
    expect(ago(2026, 11, 17, 10, 1)).toBe("agora");
    expect(ago(2026, 11, 17, 9, 55)).toBe("há 5 min");
    expect(ago(2026, 11, 17, 7, 0)).toBe("há 3 h");
    expect(ago(2026, 11, 16, 23, 0)).toBe("ontem");
    expect(ago(2026, 11, 5, 15, 0)).toBe("há 12 dias");
    expect(ago(2026, 8, 1, 15, 0)).toBe("01/09/2026");
  });

  it("a busca acha pelo nome anterior", () => {
    const view = buildTree(
      arvore({
        hosts: [host(1, "192.0.2.1", { description: "MERCADO", previousDescription: "PADARIA" })],
      }),
    );
    expect(countHosts(filterTree(view, "padaria"))).toBe(1);
  });
});

describe("widestHost", () => {
  it("acha a linha mais comprida em qualquer pasta, contando o recuo", () => {
    const view = buildTree(
      arvore({
        folders: [pasta(1, "AA"), pasta(2, "UM", 1)],
        hosts: [
          host(1, "192.0.2.1", { description: "RTR-LAB-01" }),
          host(2, "192.0.2.2", { description: "RTR-LAB-02", folderId: 2 }),
        ],
      }),
    );
    expect(widestHost(view)).toMatchObject({ host: { id: 2 }, depth: 2 });
    expect(widestHost(buildTree(arvore({})))).toBeNull();
  });
});

describe("hostLabel", () => {
  it("mostra IP · nome e a porta fora do padrão", () => {
    expect(hostLabel(host(1, "198.51.100.101", { description: "RT-01" }))).toBe(
      "198.51.100.101 · RT-01",
    );
    expect(hostLabel(host(1, "198.51.100.101", { port: 2222 }))).toBe("198.51.100.101:2222");
    expect(hostLabel(host(1, "198.51.100.101", { port: 23 }))).toBe("198.51.100.101:23");
    expect(hostLabel(host(1, "198.51.100.101", { port: 23, protocol: "telnet" }))).toBe(
      "198.51.100.101",
    );
  });
});

describe("credentialForLogin", () => {
  const tree = arvore({
    credentials: [cred(1, "noc"), cred(2, "admin")],
    hosts: [
      host(1, "198.51.100.101", { credentialId: 1 }),
      host(2, "198.51.100.102", { credentialId: 1 }),
      host(3, "192.0.2.203", { credentialId: 2 }),
    ],
  });

  it("usa a credencial do host quando o usuário é o mesmo", () => {
    expect(credentialForLogin(tree, cred(2, "admin"), "admin")).toEqual({
      credential: cred(2, "admin"),
      hostCount: 1,
      sameUsername: 1,
    });
  });

  it("acha a credencial compartilhada pelo usuário digitado", () => {
    expect(credentialForLogin(tree, cred(2, "admin"), " noc ")?.hostCount).toBe(2);
  });

  it("com usuário repetido escolhe a credencial usada por último, como o backend", () => {
    const repetido = arvore({
      credentials: [
        { ...cred(1, "noc"), name: "A-lab" },
        { ...cred(2, "noc"), name: "B-core" },
        { ...cred(3, "noc"), name: "C-nunca" },
      ],
      hosts: [
        host(1, "198.51.100.101", { credentialId: 1, lastUsedAt: 100 }),
        host(2, "198.51.100.102", { credentialId: 2, lastUsedAt: 500 }),
        host(3, "192.0.2.203", { credentialId: 2, lastUsedAt: null }),
      ],
    });
    const escolha = credentialForLogin(repetido, null, "noc");
    expect(escolha?.credential.name).toBe("B-core");
    expect(escolha?.hostCount).toBe(2);
    expect(escolha?.sameUsername).toBe(3);

    // Nenhuma usada: a de menor id.
    const semUso = arvore({ credentials: [cred(5, "x"), cred(4, "x")] });
    expect(credentialForLogin(semUso, null, "x")?.credential.id).toBe(4);
  });

  it("usuário novo ou vazio não tem aviso", () => {
    expect(credentialForLogin(tree, null, "outro")).toBeNull();
    expect(credentialForLogin(tree, null, "  ")).toBeNull();
  });
});

describe("folderPaths", () => {
  it("monta o caminho completo e ordena", () => {
    expect(folderPaths(arvore({ folders: [pasta(2, "Sub", 1), pasta(1, "POPs")] }))).toEqual([
      { id: 1, path: "POPs" },
      { id: 2, path: "POPs / Sub" },
    ]);
  });
});

describe("atalhos", () => {
  it("mostra o host também na pasta do atalho, e a busca acha pelos dois caminhos", () => {
    const tree = arvore({
      folders: [pasta(1, "CIDADE A"), pasta(2, "TROUBLESHOOTING DESTINO")],
      hosts: [host(10, "192.0.2.1", { description: "RT-BORDA", folderId: 1 })],
      shortcuts: [
        { folderId: 2, hostId: 10, position: null },
        // Atalho na própria pasta ou de host/pasta que não existe: ignorado.
        { folderId: 1, hostId: 10, position: null },
        { folderId: 9, hostId: 10, position: null },
        { folderId: 2, hostId: 99, position: null },
      ],
    });
    const view = buildTree(tree);
    const ts = view.folders.find((n) => n.folder.id === 2);
    expect(ts?.shortcuts.map((h) => h.id)).toEqual([10]);
    expect(view.folders.find((n) => n.folder.id === 1)?.shortcuts).toEqual([]);
    expect(countHosts(view)).toBe(1);
    const achado = filterTree(view, "troubleshooting borda");
    expect(achado.folders.map((n) => n.folder.id)).toEqual([2]);
  });
});

describe("ordem arrastada", () => {
  it("o que foi ordenado vem primeiro; atalho e host se misturam na ordem escolhida", () => {
    const view = buildTree(
      arvore({
        folders: [pasta(1, "B"), { ...pasta(2, "Z"), position: 0 }, pasta(3, "TS")],
        hosts: [
          host(10, "192.0.2.10", { folderId: 3, description: "A-HOST" }),
          host(11, "192.0.2.11", { folderId: 3, description: "B-HOST", position: 1 }),
          host(12, "192.0.2.12", { folderId: 1, description: "BORDA" }),
        ],
        shortcuts: [{ folderId: 3, hostId: 12, position: 0 }],
      }),
    );
    expect(view.folders.map((n) => n.folder.name)).toEqual(["Z", "B", "TS"]);
    const ts = view.folders.find((n) => n.folder.id === 3);
    expect(ts?.items.map((i) => `${i.kind}${i.host.id}`)).toEqual([
      "shortcut12",
      "host11",
      "host10",
    ]);
  });
});

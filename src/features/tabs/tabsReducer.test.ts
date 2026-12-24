import { describe, expect, it } from "vitest";
import {
  emptyTabs,
  sessionKey,
  tabSessionKey,
  tabsReducer,
  type TabsAction,
  type TabsState,
} from "./tabsReducer";

const ps = { kind: "local", shell: "powershell" } as const;
const cmd = { kind: "local", shell: "cmd" } as const;

const aplicar = (acoes: TabsAction[], inicial: TabsState = emptyTabs) =>
  acoes.reduce(tabsReducer, inicial);

describe("tabsReducer", () => {
  it("abrir cria aba com título e ativa ela", () => {
    const estado = aplicar([
      { type: "open", target: ps },
      { type: "open", target: cmd },
    ]);
    expect(estado.tabs.map((t) => t.title)).toEqual(["PowerShell 1", "cmd 2"]);
    expect(estado.activeId).toBe(2);
  });

  it("arrastar muda a ordem e mantém a aba ativa", () => {
    const tres = aplicar([
      { type: "open", target: ps },
      { type: "open", target: cmd },
      { type: "open", target: ps },
    ]);
    const mover = (id: number, target: number, where: "before" | "after") =>
      tabsReducer(tres, { type: "move", id, target, where });
    expect(mover(3, 1, "before").tabs.map((t) => t.id)).toEqual([3, 1, 2]);
    expect(mover(1, 2, "after").tabs.map((t) => t.id)).toEqual([2, 1, 3]);
    expect(mover(1, 3, "after").tabs.map((t) => t.id)).toEqual([2, 3, 1]);
    expect(mover(1, 3, "after").activeId).toBe(3);
    expect(mover(1, 1, "after")).toBe(tres);
    expect(mover(1, 99, "after")).toBe(tres);
    expect(mover(99, 1, "after")).toBe(tres);
  });

  it("aba do WSL se chama Linux", () => {
    const estado = aplicar([{ type: "open", target: { kind: "local", shell: "wsl" } }]);
    expect(estado.tabs.map((t) => t.title)).toEqual(["Linux 1"]);
  });

  it("fechar a ativa ativa a vizinha da esquerda", () => {
    const estado = aplicar([
      { type: "open", target: ps },
      { type: "open", target: cmd },
      { type: "open", target: cmd },
      { type: "activate", id: 2 },
      { type: "close", id: 2 },
    ]);
    expect(estado.tabs.map((t) => t.id)).toEqual([1, 3]);
    expect(estado.activeId).toBe(1);
  });

  it("fechar a primeira ativa a nova primeira; fechar a última deixa sem ativa", () => {
    let estado = aplicar([
      { type: "open", target: ps },
      { type: "open", target: cmd },
      { type: "activate", id: 1 },
      { type: "close", id: 1 },
    ]);
    expect(estado.activeId).toBe(2);

    estado = tabsReducer(estado, { type: "close", id: 2 });
    expect(estado.tabs).toEqual([]);
    expect(estado.activeId).toBeNull();
  });

  it("fechar uma inativa não muda a ativa", () => {
    const estado = aplicar([
      { type: "open", target: ps },
      { type: "open", target: cmd },
      { type: "close", id: 1 },
    ]);
    expect(estado.activeId).toBe(2);
  });

  it("ids não são reutilizados e ações com id desconhecido não mudam nada", () => {
    const antes = aplicar([
      { type: "open", target: ps },
      { type: "close", id: 1 },
      { type: "open", target: cmd },
    ]);
    expect(antes.tabs[0]?.id).toBe(2);
    expect(tabsReducer(antes, { type: "close", id: 99 })).toBe(antes);
    expect(tabsReducer(antes, { type: "activate", id: 99 })).toBe(antes);
  });
  it("aba SSH começa com o endereço (porta só se não for 22)", () => {
    const estado = aplicar([
      { type: "open", target: { kind: "ssh", address: "192.0.2.33" } },
      { type: "open", target: { kind: "ssh", address: "127.0.0.1", port: 2222 } },
    ]);
    expect(estado.tabs.map((t) => t.title)).toEqual(["192.0.2.33", "127.0.0.1:2222"]);
    expect(estado.tabs.every((t) => !t.legacy && !t.attention)).toBe(true);
  });

  it("update troca título e avisos; sem mudança devolve o mesmo estado", () => {
    const antes = aplicar([{ type: "open", target: { kind: "ssh", address: "198.51.100.101" } }]);
    const depois = tabsReducer(antes, {
      type: "update",
      id: 1,
      title: "198.51.100.101 · RT-01",
      legacy: true,
    });
    expect(depois.tabs[0]).toMatchObject({
      title: "198.51.100.101 · RT-01",
      legacy: true,
      attention: false,
    });
    expect(tabsReducer(depois, { type: "update", id: 1, legacy: true })).toBe(depois);
    expect(tabsReducer(depois, { type: "update", id: 99, title: "x" })).toBe(depois);
  });
});

describe("fechar várias", () => {
  const abrir = (estado: TabsState, address: string) =>
    tabsReducer(estado, { type: "open", target: { kind: "ssh", address } });

  it("fechar as outras mantém a escolhida ativa; fechar todas zera", () => {
    let estado = ["192.0.2.1", "192.0.2.2", "192.0.2.3"].reduce(abrir, emptyTabs);
    estado = tabsReducer(estado, { type: "activate", id: 2 });
    const outras = tabsReducer(estado, { type: "closeMany", ids: [1, 3] });
    expect(outras.tabs.map((t) => t.id)).toEqual([2]);
    expect(outras.activeId).toBe(2);
    const todas = tabsReducer(estado, { type: "closeMany", ids: [1, 2, 3] });
    expect(todas.tabs).toEqual([]);
    expect(todas.activeId).toBeNull();
  });

  it("fechou a ativa: vai para a sobrevivente da esquerda", () => {
    let estado = ["192.0.2.1", "192.0.2.2", "192.0.2.3", "192.0.2.4"].reduce(abrir, emptyTabs);
    estado = tabsReducer(estado, { type: "activate", id: 3 });
    expect(tabsReducer(estado, { type: "closeMany", ids: [2, 3] }).activeId).toBe(1);
    expect(tabsReducer(estado, { type: "closeMany", ids: [1, 2, 3] }).activeId).toBe(4);
    expect(tabsReducer(estado, { type: "closeMany", ids: [99] })).toBe(estado);
  });

  it("trocar protocolo mantém a aba e vai para a porta padrão do novo", () => {
    const estado = aplicar([
      { type: "open", target: ps },
      { type: "open", target: { kind: "telnet", address: "192.0.2.10", port: 23 } },
      { type: "switchProtocol", id: 2, protocol: "ssh" },
    ]);
    expect(estado.tabs[1]).toMatchObject({
      id: 2,
      target: { kind: "ssh", address: "192.0.2.10" },
      title: "192.0.2.10",
    });
    expect(estado.tabs[1]?.target).not.toHaveProperty("port");
    expect(estado.tabs.length).toBe(2);
    expect(estado.activeId).toBe(2);
  });

  it("trocar protocolo ignora shell local, aba inexistente e o mesmo protocolo", () => {
    const estado = aplicar([
      { type: "open", target: ps },
      { type: "open", target: { kind: "ssh", address: "192.0.2.10" } },
    ]);
    expect(tabsReducer(estado, { type: "switchProtocol", id: 1, protocol: "ssh" })).toBe(estado);
    expect(tabsReducer(estado, { type: "switchProtocol", id: 99, protocol: "ssh" })).toBe(estado);
    expect(tabsReducer(estado, { type: "switchProtocol", id: 2, protocol: "ssh" })).toBe(estado);
  });

  it("a mesma conexão tem a mesma chave na aba e na árvore", () => {
    expect(sessionKey("telnet", "OLT-01.example", undefined)).toBe(
      sessionKey("telnet", "olt-01.example", 23),
    );
    expect(sessionKey("ssh", "192.0.2.1", 22)).not.toBe(sessionKey("telnet", "192.0.2.1", 22));
    expect(tabSessionKey({ kind: "local", shell: "cmd" })).toBeNull();
  });
});

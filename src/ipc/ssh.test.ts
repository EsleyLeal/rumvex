import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();

/** Channel falso: guarda o callback para o teste simular mensagens do backend. */
class FakeChannel<T> {
  constructor(public onmessage: (message: T) => void) {}
}

vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock, Channel: FakeChannel }));

const { prepareSsh, openSshSession, answerHostKey, listSshKeyFiles } = await import("./ssh");
const { isCommandError } = await import("./error");

describe("ssh IPC", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("prepareSsh manda porta nula quando não informada", async () => {
    invokeMock.mockResolvedValue({ needsLogin: true });
    await prepareSsh("192.0.2.33");
    await prepareSsh("198.51.100.101", 2222);
    expect(invokeMock.mock.calls).toEqual([
      ["ssh_prepare", { address: "192.0.2.33", port: null }],
      ["ssh_prepare", { address: "198.51.100.101", port: 2222 }],
    ]);
  });

  it("openSshSession monta o pedido e entrega saída, fim e eventos", async () => {
    invokeMock.mockResolvedValue({ sessionId: 5, saveFailed: false });
    const onOutput = vi.fn();
    const onExit = vi.fn();
    const onEvent = vi.fn();

    const aberta = await openSshSession({
      address: "192.0.2.33",
      login: { username: "noc", password: "x", save: true },
      cols: 120,
      rows: 40,
      onOutput,
      onExit,
      onEvent,
    });

    expect(aberta.sessionId).toBe(5);
    const [comando, args] = invokeMock.mock.calls[0] as [string, Record<string, unknown>];
    expect(comando).toBe("session_open_ssh");
    expect(args.request).toEqual({
      address: "192.0.2.33",
      port: null,
      login: { username: "noc", password: "x", save: true },
      credentialId: null,
      legacyAlgorithms: null,
      replaceEquipment: false,
      cols: 120,
      rows: 40,
    });

    (args.onOutput as FakeChannel<ArrayBuffer>).onmessage(new Uint8Array([35]).buffer);
    expect(onOutput).toHaveBeenCalledWith(new Uint8Array([35]));

    const evento = {
      type: "hostKeyPrompt",
      promptId: 1,
      address: "192.0.2.33",
      port: 22,
      algorithm: "ssh-ed25519",
      fingerprint: "SHA256:abc",
    };
    (args.onEvent as FakeChannel<unknown>).onmessage(evento);
    expect(onEvent).toHaveBeenCalledWith(evento);

    (args.onExit as FakeChannel<unknown>).onmessage({ code: null, connectionLost: true });
    expect(onExit).toHaveBeenCalledWith({ code: null, connectionLost: true });
  });

  it("answerHostKey manda só o id e a decisão, nunca a chave", async () => {
    invokeMock.mockResolvedValue(undefined);
    await answerHostKey(7, true);
    expect(invokeMock).toHaveBeenCalledWith("ssh_host_key_answer", { promptId: 7, accept: true });
  });

  it("listSshKeyFiles não manda nada e devolve os caminhos", async () => {
    invokeMock.mockResolvedValue(["C:\\chaves\\id"]);
    expect(await listSshKeyFiles()).toEqual(["C:\\chaves\\id"]);
    expect(invokeMock).toHaveBeenCalledWith("ssh_key_files");
  });

  it("erro tipado do backend é reconhecido por categoria", async () => {
    const erro = { kind: "authFailed", message: "usuário ou senha incorretos" };
    invokeMock.mockRejectedValue(erro);
    const falha = await openSshSession({
      address: "198.51.100.101",
      cols: 80,
      rows: 24,
      onOutput: vi.fn(),
      onExit: vi.fn(),
      onEvent: vi.fn(),
    }).catch((e: unknown) => e);
    expect(isCommandError(falha, "authFailed")).toBe(true);
    expect(isCommandError(falha, "timeout")).toBe(false);
    expect(isCommandError(new Error("x"))).toBe(false);
  });
});

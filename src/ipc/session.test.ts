import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();

/** Channel falso: guarda o callback para o teste simular mensagens do backend. */
class FakeChannel<T> {
  constructor(public onmessage: (message: T) => void) {}
}

vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock, Channel: FakeChannel }));

const { openLocalSession, writeSession, resizeSession, closeSession } = await import("./session");

describe("session IPC", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("openLocalSession chama session_open_local e entrega bytes como Uint8Array", async () => {
    invokeMock.mockResolvedValue(7);
    const onOutput = vi.fn();
    const onExit = vi.fn();

    const id = await openLocalSession({
      shell: "powershell",
      cols: 80,
      rows: 24,
      onOutput,
      onExit,
    });

    expect(id).toBe(7);
    const [comando, args] = invokeMock.mock.calls[0] as [string, Record<string, unknown>];
    expect(comando).toBe("session_open_local");
    expect(args).toMatchObject({ shell: "powershell", cols: 80, rows: 24 });

    const saida = args.onOutput as FakeChannel<ArrayBuffer>;
    saida.onmessage(new Uint8Array([104, 105]).buffer);
    expect(onOutput).toHaveBeenCalledWith(new Uint8Array([104, 105]));

    const fim = args.onExit as FakeChannel<{ code: number | null; connectionLost: boolean }>;
    fim.onmessage({ code: 0, connectionLost: false });
    expect(onExit).toHaveBeenCalledWith({ code: 0, connectionLost: false });
  });

  it("writeSession, resizeSession e closeSession chamam os comandos certos", async () => {
    invokeMock.mockResolvedValue(undefined);

    await writeSession(3, "show run\r");
    await resizeSession(3, 120, 40);
    await closeSession(3);

    expect(invokeMock.mock.calls).toEqual([
      ["session_write", { id: 3, data: "show run\r" }],
      ["session_resize", { id: 3, cols: 120, rows: 40 }],
      ["session_close", { id: 3 }],
    ]);
  });

  it("propaga o erro tipado do backend", async () => {
    const erro = { kind: "notFound", message: "sessão não encontrada" };
    invokeMock.mockRejectedValue(erro);

    await expect(writeSession(99, "x")).rejects.toEqual(erro);
  });
});

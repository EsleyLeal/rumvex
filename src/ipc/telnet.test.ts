import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn<(command: string, args: unknown) => Promise<unknown>>(() =>
  Promise.resolve({ sessionId: 1 }),
);
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (command: string, args: unknown) => invoke(command, args),
  Channel: class {
    constructor(public onmessage: (value: unknown) => void) {}
  },
}));

const { openTelnetSession, sendLogin } = await import("./telnet");

describe("telnet IPC", () => {
  beforeEach(() => invoke.mockClear());

  it("pede o login salvo pelo id, sem senha no pedido", async () => {
    await sendLogin(7, 3, "password");
    expect(invoke).toHaveBeenCalledWith("session_send_login", {
      sessionId: 7,
      credentialId: 3,
      field: "password",
    });
  });

  it("monta o pedido sem login e entrega saída, fim e eventos", async () => {
    const onOutput = vi.fn();
    const onExit = vi.fn();
    const onEvent = vi.fn();
    await openTelnetSession({
      address: "192.0.2.1",
      cols: 120,
      rows: 40,
      onOutput,
      onExit,
      onEvent,
    });
    const [command, args] = invoke.mock.calls[0] as [
      string,
      Record<string, { onmessage: (value: unknown) => void }> & { request: unknown },
    ];
    expect(command).toBe("session_open_telnet");
    expect(args.request).toEqual({ address: "192.0.2.1", port: null, cols: 120, rows: 40 });

    args.onOutput?.onmessage(new Uint8Array([104, 105]).buffer);
    expect(onOutput).toHaveBeenCalledWith(new Uint8Array([104, 105]));
    const fim = { code: null, connectionLost: true };
    args.onExit?.onmessage(fim);
    expect(onExit).toHaveBeenCalledWith(fim);
    const nome = { type: "nameDetected", name: "SW-01" };
    args.onEvent?.onmessage(nome);
    expect(onEvent).toHaveBeenCalledWith(nome);
  });
});

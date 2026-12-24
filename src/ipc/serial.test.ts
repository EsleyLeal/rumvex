import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn<(command: string, args: unknown) => Promise<unknown>>(() =>
  Promise.resolve({ sessionId: 1, path: "COM3", baud: 9600 }),
);
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (command: string, args: unknown) => invoke(command, args),
  Channel: class {
    constructor(public onmessage: (value: unknown) => void) {}
  },
}));

const { openSerialSession, listSerialPorts } = await import("./serial");

describe("serial IPC", () => {
  beforeEach(() => invoke.mockClear());

  it("lista as portas pelo comando próprio", async () => {
    invoke.mockResolvedValueOnce([{ name: "COM3", description: "USB Serial" }]);
    const ports = await listSerialPorts();
    expect(invoke).toHaveBeenCalledWith("serial_list_ports", undefined);
    expect(ports).toEqual([{ name: "COM3", description: "USB Serial" }]);
  });

  it("monta o pedido com porta e velocidade e entrega saída e fim", async () => {
    const onOutput = vi.fn();
    const onExit = vi.fn();
    await openSerialSession({ path: "COM3", baud: 115200, cols: 120, rows: 40, onOutput, onExit });
    const [command, args] = invoke.mock.calls[0] as [
      string,
      Record<string, { onmessage: (value: unknown) => void }> & { request: unknown },
    ];
    expect(command).toBe("session_open_serial");
    expect(args.request).toEqual({ path: "COM3", baud: 115200, cols: 120, rows: 40 });

    args.onOutput?.onmessage(new Uint8Array([104, 105]).buffer);
    expect(onOutput).toHaveBeenCalledWith(new Uint8Array([104, 105]));
    const fim = { code: null, connectionLost: true };
    args.onExit?.onmessage(fim);
    expect(onExit).toHaveBeenCalledWith(fim);
  });
});

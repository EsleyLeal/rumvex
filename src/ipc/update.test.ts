import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn<(command: string, args?: unknown) => Promise<unknown>>(() =>
  Promise.resolve(null),
);
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (command: string, args?: unknown) => invoke(command, args),
  Channel: class {
    constructor(public onmessage: (value: unknown) => void) {}
  },
}));

const { checkUpdate, installUpdate } = await import("./update");

describe("update IPC", () => {
  beforeEach(() => invoke.mockClear());

  it("verificar não manda nada: o endereço fica no app", async () => {
    expect(await checkUpdate()).toBeNull();
    expect(invoke).toHaveBeenCalledWith("update_check", undefined);
  });

  it("instalar manda só a versão vista e o canal de progresso", async () => {
    const seen: unknown[] = [];
    await installUpdate("0.1.0-beta.2", (p) => seen.push(p));
    const [command, args] = invoke.mock.calls[0] ?? [];
    expect(command).toBe("update_install");
    const channel = (args as { onProgress: { onmessage: (v: unknown) => void } }).onProgress;
    expect(Object.keys(args as object)).toEqual(["version", "onProgress"]);
    expect((args as { version: string }).version).toBe("0.1.0-beta.2");
    channel.onmessage({ kind: "downloading", percent: 40 });
    expect(seen).toEqual([{ kind: "downloading", percent: 40 }]);
  });
});

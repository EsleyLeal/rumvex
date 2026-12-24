import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn<(command: string, args?: unknown) => Promise<unknown>>(() =>
  Promise.resolve(null),
);
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (command: string, args?: unknown) => invoke(command, args),
}));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({ label: "win-0" }),
}));

const { isMainWindow, openWindow, windowTarget } = await import("./window");

describe("janelas IPC", () => {
  beforeEach(() => invoke.mockClear());

  it("abrir manda só protocolo, endereço e porta", async () => {
    const extra = { protocol: "ssh", address: "192.0.2.1", port: 22, x: 1 } as never;
    await openWindow(extra);
    expect(invoke).toHaveBeenCalledWith("window_open", {
      target: { protocol: "ssh", address: "192.0.2.1", port: 22 },
    });
  });

  it("janela extra pede o alvo e não é a principal", async () => {
    expect(await windowTarget()).toBeNull();
    expect(invoke).toHaveBeenCalledWith("window_target", undefined);
    expect(isMainWindow()).toBe(false);
  });
});

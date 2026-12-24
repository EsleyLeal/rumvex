import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

const { getAppInfo } = await import("./app");

describe("getAppInfo", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("chama o comando app_info e devolve o resultado tipado", async () => {
    const info = { name: "Rumvex", version: "0.1.0", coreVersion: "0.1.0" };
    invokeMock.mockResolvedValue(info);

    await expect(getAppInfo()).resolves.toEqual(info);
    expect(invokeMock).toHaveBeenCalledWith("app_info");
  });

  it("propaga erro do backend", async () => {
    invokeMock.mockRejectedValue(new Error("falhou"));
    await expect(getAppInfo()).rejects.toThrow("falhou");
  });
});

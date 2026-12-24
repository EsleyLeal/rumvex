import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { lookupMac } = await import("./mac");

describe("lookupMac", () => {
  beforeEach(() => invoke.mockReset());

  it("chama mac_lookup com o texto do MAC", async () => {
    const info = { mac: "00:00:0c:12:34:56", kind: "universal", vendor: "Cisco", note: null };
    invoke.mockResolvedValue(info);
    await expect(lookupMac("0000.0c12.3456")).resolves.toEqual(info);
    expect(invoke).toHaveBeenCalledWith("mac_lookup", { mac: "0000.0c12.3456" });
  });
});

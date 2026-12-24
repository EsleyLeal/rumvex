import { describe, expect, it, vi } from "vitest";

const invoke = vi.fn<(command: string, args: unknown) => Promise<unknown>>(() =>
  Promise.resolve(undefined),
);
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (command: string, args: unknown) => invoke(command, args),
}));

const ipc = await import("./history");

describe("histórico IPC", () => {
  it("manda só ids e números (nunca um caminho)", async () => {
    await ipc.getHistory(4);
    await ipc.setHistoryEnabled(4, true);
    await ipc.readHistory(9, null);
    await ipc.readHistory(9, 3);
    await ipc.deleteHistory(9);
    await ipc.deleteAllHistory(4);
    expect(invoke.mock.calls).toEqual([
      ["history_list", { hostId: 4 }],
      ["history_set_enabled", { hostId: 4, enabled: true }],
      ["history_read", { id: 9, part: null }],
      ["history_read", { id: 9, part: 3 }],
      ["history_delete", { id: 9 }],
      ["history_delete_all", { hostId: 4 }],
    ]);
  });
});

import { describe, expect, it, vi } from "vitest";

const invoke = vi.fn<(command: string, args: unknown) => Promise<unknown>>(() =>
  Promise.resolve({ folder: "192.0.2.1 - RT-01", fileName: "x.txt" }),
);
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (command: string, args: unknown) => invoke(command, args),
}));

const { backupTimestamp, saveBackup } = await import("./backup");

describe("backup IPC", () => {
  it("manda só o id do host, o texto e a data (nunca um caminho)", async () => {
    await saveBackup(4, "hostname RT-01\r\n", "2026-12-18_1530");
    expect(invoke).toHaveBeenCalledWith("backup_save", {
      hostId: 4,
      content: "hostname RT-01\r\n",
      takenAt: "2026-12-18_1530",
    });
  });

  it("data no formato do nome do arquivo", () => {
    expect(backupTimestamp(new Date(2026, 0, 5, 7, 3))).toBe("2026-01-05_0703");
  });
});

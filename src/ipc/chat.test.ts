import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn<(command: string, args?: unknown) => Promise<unknown>>(() =>
  Promise.resolve(null),
);
class FakeChannel<T> {
  constructor(public onmessage: (message: T) => void) {}
}
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (command: string, args?: unknown) => invoke(command, args),
  Channel: FakeChannel,
}));

const { openChat, showChatDownload } = await import("./chat");

describe("chat IPC", () => {
  beforeEach(() => invoke.mockClear());

  it("abre o chat sem mandar endereço nenhum, só o canal de avisos", async () => {
    const onEvent = vi.fn();
    await openChat(onEvent);
    const [command, args] = invoke.mock.calls[0] ?? [];
    expect(command).toBe("chat_open");
    expect(Object.keys(args as object)).toEqual(["onEvent"]);
    (args as { onEvent: FakeChannel<unknown> }).onEvent.onmessage({
      kind: "downloaded",
      id: 0,
      name: "oi.txt",
    });
    expect(onEvent).toHaveBeenCalledWith({ kind: "downloaded", id: 0, name: "oi.txt" });
  });

  it("mostrar download manda só o número", async () => {
    await showChatDownload(3);
    expect(invoke).toHaveBeenCalledWith("chat_show_download", { id: 3 });
  });
});

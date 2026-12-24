import { describe, expect, it, vi } from "vitest";
import { MAX_PENDING_BYTES, createInputQueue } from "./inputQueue";

/** Deixa as Promises pendentes da fila andarem. */
const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("createInputQueue", () => {
  it("guarda o que chega antes da sessão e envia na ordem depois", async () => {
    const write = vi.fn().mockResolvedValue(undefined);
    const queue = createInputQueue({ write });

    queue.send("\x1b[1;1R"); // resposta do xterm ao pedido de posição do ConPTY
    queue.send("dir\r");
    await flush();
    expect(write).not.toHaveBeenCalled();

    queue.setSession(7);
    await flush();
    expect(write.mock.calls).toEqual([
      [7, "\x1b[1;1R"],
      [7, "dir\r"],
    ]);
  });

  it("envia um por vez, mantendo a ordem mesmo com envio lento", async () => {
    const ordem: string[] = [];
    let liberar: () => void = () => undefined;
    const write = vi.fn((_id: number, data: string) => {
      ordem.push(`início ${data}`);
      return new Promise<void>((resolve) => {
        liberar = () => {
          ordem.push(`fim ${data}`);
          resolve();
        };
      });
    });
    const queue = createInputQueue({ write });
    queue.setSession(1);

    queue.send("a");
    queue.send("b");
    await flush();
    expect(ordem).toEqual(["início a"]);

    liberar();
    await flush();
    liberar();
    await flush();
    expect(ordem).toEqual(["início a", "fim a", "início b", "fim b"]);
  });

  it("fatia colagem acima de 64 KB", async () => {
    const write = vi.fn().mockResolvedValue(undefined);
    const queue = createInputQueue({ write });
    queue.setSession(1);

    queue.send("x".repeat(64 * 1024 + 10));
    await flush();

    expect(write).toHaveBeenCalledTimes(2);
    expect((write.mock.calls[0] as [number, string])[1]).toHaveLength(64 * 1024);
    expect((write.mock.calls[1] as [number, string])[1]).toHaveLength(10);
  });

  it("tenta de novo quando o backend responde busy", async () => {
    const write = vi
      .fn()
      .mockRejectedValueOnce({ kind: "busy", message: "ocupada" })
      .mockRejectedValueOnce({ kind: "busy", message: "ocupada" })
      .mockResolvedValue(undefined);
    const delay = vi.fn().mockResolvedValue(undefined);
    const queue = createInputQueue({ write, delay });
    queue.setSession(1);

    queue.send("show run\r");
    await flush();

    expect(write).toHaveBeenCalledTimes(3);
    expect(delay).toHaveBeenCalledTimes(2);
  });

  it("erro definitivo avisa onError e descarta o pendente", async () => {
    const erro = { kind: "closed", message: "sessão encerrada" };
    const write = vi.fn().mockRejectedValue(erro);
    const onError = vi.fn();
    const queue = createInputQueue({ write, onError });

    queue.send("a");
    queue.send("b");
    queue.setSession(1);
    await flush();

    expect(write).toHaveBeenCalledTimes(1);
    expect(onError).toHaveBeenCalledWith(erro);
  });

  it("depois de dispose não envia nada", async () => {
    const write = vi.fn().mockResolvedValue(undefined);
    const queue = createInputQueue({ write });

    queue.send("a");
    queue.dispose();
    queue.setSession(1);
    queue.send("b");
    await flush();

    expect(write).not.toHaveBeenCalled();
  });

  it("recusa colagem acima do teto de pendentes e avisa onError", async () => {
    const write = vi.fn().mockResolvedValue(undefined);
    const onError = vi.fn();
    const queue = createInputQueue({ write, onError });

    queue.send("x".repeat(MAX_PENDING_BYTES + 1)); // ainda sem sessão: tudo ficaria pendente
    queue.send("ok\r");
    queue.setSession(1);
    await flush();

    expect(onError).toHaveBeenCalledWith(expect.objectContaining({ kind: "tooLarge" }));
    expect(write.mock.calls).toEqual([[1, "ok\r"]]);
  });

  it("colagem ASCII até o teto é aceita (conta bytes reais, não o pior caso)", async () => {
    const write = vi.fn().mockResolvedValue(undefined);
    const onError = vi.fn();
    const queue = createInputQueue({ write, onError });

    queue.send("x".repeat(MAX_PENDING_BYTES));
    queue.setSession(1);
    await flush();

    expect(onError).not.toHaveBeenCalled();
    expect(write).toHaveBeenCalledTimes(MAX_PENDING_BYTES / (64 * 1024));
  });

  it("dispose interrompe novas tentativas de busy", async () => {
    const write = vi.fn().mockRejectedValue({ kind: "busy", message: "ocupada" });
    let liberarEspera: () => void = () => undefined;
    const delay = vi.fn(() => new Promise<void>((resolve) => (liberarEspera = resolve)));
    const queue = createInputQueue({ write, delay });
    queue.setSession(1);

    queue.send("a");
    await flush();
    expect(write).toHaveBeenCalledTimes(1);

    queue.dispose();
    liberarEspera();
    await flush();
    expect(write).toHaveBeenCalledTimes(1);
  });
});

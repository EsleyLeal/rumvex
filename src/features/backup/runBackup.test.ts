import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { BackupError, IDLE_MS, runBackup, SETTLE_MS, type BackupIo } from "./runBackup";

const encode = (text: string) => new TextEncoder().encode(text);

/** Equipamento falso: guarda o que foi mandado e entrega saída quando o teste pedir. */
function fakeIo(prompt = "RT-01#") {
  let listener: ((bytes: Uint8Array) => void) | null = null;
  let typed = 0;
  const sent: string[] = [];
  const io: BackupIo = {
    currentLine: () => Promise.resolve(prompt),
    send: (text) => {
      sent.push(text);
      return Promise.resolve();
    },
    onOutput: (l) => {
      listener = l;
      return () => {
        listener = null;
      };
    },
    typed: () => typed,
  };
  return {
    io,
    sent,
    output: (text: string) => listener?.(encode(text)),
    type: () => typed++,
    listening: () => listener !== null,
  };
}

const CONFIG = "show running-config\r\nhostname RT-01\r\ninterface Gi0/1\r\nend\r\nRT-01#";

describe("runBackup", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("manda o comando, passa a página e termina com o prompt parado", async () => {
    const dev = fakeIo();
    const done = runBackup(dev.io, "show running-config");
    await vi.advanceTimersByTimeAsync(0);
    expect(dev.sent).toEqual(["show running-config\r"]);
    dev.output("show running-config\r\nhostname RT-01\r\n --More-- ");
    expect(dev.sent).toEqual(["show running-config\r", " "]);
    dev.output("\b\b\b\b\b\b\b\b\b\binterface Gi0/1\r\nend\r\nRT-01#");
    await vi.advanceTimersByTimeAsync(SETTLE_MS + 10);
    await expect(done).resolves.toEqual({
      content: "hostname RT-01\r\ninterface Gi0/1\r\nend\r\n",
      complete: true,
    });
    expect(dev.listening()).toBe(false);
  });

  it("recusa comando que não é só leitura, sem mandar nada", async () => {
    const dev = fakeIo();
    await expect(runBackup(dev.io, "show run | redirect flash:x")).rejects.toBeInstanceOf(
      BackupError,
    );
    expect(dev.sent).toEqual([]);
  });

  it("não responde à pausa se o usuário acabou de digitar", async () => {
    const dev = fakeIo();
    const done = runBackup(dev.io, "show running-config");
    const check = expect(done).rejects.toThrow(/digitou/);
    await vi.advanceTimersByTimeAsync(0);
    dev.type();
    dev.output("show running-config\r\nhostname RT-01\r\n --More-- ");
    await check;
    expect(dev.sent).toEqual(["show running-config\r"]);
  });

  it("recusa começar fora do prompt", async () => {
    const dev = fakeIo("Password:");
    await expect(runBackup(dev.io, "show running-config")).rejects.toBeInstanceOf(BackupError);
    expect(dev.sent).toEqual([]);
  });

  it("para se o usuário digitar", async () => {
    const dev = fakeIo();
    const done = runBackup(dev.io, "show running-config");
    const check = expect(done).rejects.toThrow(/digitou/);
    await vi.advanceTimersByTimeAsync(0);
    dev.type();
    await vi.advanceTimersByTimeAsync(600);
    await check;
    expect(dev.listening()).toBe(false);
  });

  it("para se o equipamento não responder", async () => {
    const dev = fakeIo();
    const done = runBackup(dev.io, "show running-config");
    const check = expect(done).rejects.toThrow(/parou de responder/);
    await vi.advanceTimersByTimeAsync(IDLE_MS + 1000);
    await check;
  });

  it("cancelar não salva nada", async () => {
    const dev = fakeIo();
    const controller = new AbortController();
    const done = runBackup(dev.io, "show running-config", controller.signal);
    const check = expect(done).rejects.toThrow(/cancelado/);
    await vi.advanceTimersByTimeAsync(0);
    dev.output("show running-config\r\nhostname RT-01\r\n");
    controller.abort();
    await check;
  });

  it("erro do equipamento não vira backup", async () => {
    const dev = fakeIo();
    const done = runBackup(dev.io, "show running-config");
    const check = expect(done).rejects.toThrow(/não mostrou a configuração/);
    await vi.advanceTimersByTimeAsync(0);
    dev.output("show running-config\r\n% Invalid input detected at '^' marker.\r\nRT-01#");
    await vi.advanceTimersByTimeAsync(SETTLE_MS + 10);
    await check;
  });

  it("linha igual ao prompt seguida de mais saída não encerra", async () => {
    const dev = fakeIo();
    const done = runBackup(dev.io, "show running-config");
    await vi.advanceTimersByTimeAsync(0);
    dev.output(CONFIG.replace("end\r\nRT-01#", "RT-01#"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS / 2);
    dev.output("\r\nend\r\nRT-01#");
    await vi.advanceTimersByTimeAsync(SETTLE_MS + 10);
    expect((await done).content).toContain("end\r\n");
  });
});

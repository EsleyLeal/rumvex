import { describe, expect, it, vi } from "vitest";

import type { CommandError } from "../../ipc/error";
import type { OpenedSerial, OpenSerialSessionOptions } from "../../ipc/serial";
import type { ExitInfo } from "../../ipc/session";
import type { TerminalHandle } from "../terminal/handle";
import {
  initialSerialState,
  serialReducer,
  type SerialAction,
  type SerialState,
} from "./serialConnection";
import { createSerialController, type SerialIpc } from "./serialController";

// O controlador importa os wrappers reais; o `invoke` nunca pode ser chamado nos testes.
vi.mock("@tauri-apps/api/core", () => ({
  invoke: () => Promise.reject(new Error("invoke não deveria ser chamado")),
  Channel: class {},
}));

const flush = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

interface Open {
  options: OpenSerialSessionOptions;
  resolve: (value: OpenedSerial) => void;
  reject: (error: CommandError) => void;
}

function montar() {
  let state: SerialState = initialSerialState("COM3", 9600);
  const dispatch = (action: SerialAction) => {
    state = serialReducer(state, action);
  };
  const opens: Open[] = [];
  const ipc = {
    openSerialSession: vi.fn(
      (options: OpenSerialSessionOptions) =>
        new Promise<OpenedSerial>((resolve, reject) => opens.push({ options, resolve, reject })),
    ),
    closeSession: vi.fn(() => Promise.resolve()),
  } satisfies SerialIpc;
  const terminal = {
    size: () => ({ cols: 80, rows: 24 }),
    write: vi.fn(),
    notice: vi.fn(),
    attach: vi.fn(),
    detach: vi.fn(),
    focus: vi.fn(),
    currentLine: () => Promise.resolve(""),
    inputCount: () => 0,
    send: () => Promise.resolve(),
    onOutput: () => () => undefined,
    vendor: () => null,
  } satisfies TerminalHandle;
  const controller = createSerialController({ path: "COM3", baud: 9600, terminal, dispatch, ipc });
  const open = (index: number) => opens[index] as Open;
  return { controller, ipc, terminal, opens, open, state: () => state };
}

const opened = (sessionId: number): OpenedSerial => ({ sessionId, path: "COM3", baud: 9600 });

describe("createSerialController", () => {
  it("abre a porta, avisa que é texto puro e liga o terminal", async () => {
    const t = montar();
    t.controller.start();
    expect(t.terminal.notice).toHaveBeenCalledWith(expect.stringContaining("texto puro"));
    expect(t.ipc.openSerialSession).toHaveBeenCalledWith(
      expect.objectContaining({ path: "COM3", baud: 9600, cols: 80, rows: 24 }),
    );
    t.open(0).resolve(opened(7));
    await flush();
    expect(t.terminal.attach).toHaveBeenCalledWith(7);
    expect(t.terminal.focus).toHaveBeenCalled();
    expect(t.state().phase.kind).toBe("connected");
    expect(t.state().sessionId).toBe(7);
  });

  it("fechar a aba enquanto abre encerra a sessão que chegar depois", async () => {
    const t = montar();
    t.controller.start();
    t.controller.dispose();
    t.open(0).resolve(opened(9));
    await flush();
    expect(t.ipc.closeSession).toHaveBeenCalledWith(9);
    expect(t.terminal.attach).not.toHaveBeenCalled();
  });

  it("falha ao abrir vira fase 'failed' com a mensagem", async () => {
    const t = montar();
    t.controller.start();
    t.open(0).reject({ kind: "notFound", message: "a porta serial não existe" });
    await flush();
    const { phase } = t.state();
    expect(phase.kind).toBe("failed");
    if (phase.kind === "failed") expect(phase.error.kind).toBe("notFound");
    expect(t.terminal.notice).toHaveBeenCalledWith("a porta serial não existe");
  });

  it("fim da sessão (cabo removido) vira fase 'ended' marcando a queda", async () => {
    const t = montar();
    t.controller.start();
    t.open(0).resolve(opened(3));
    await flush();
    const info: ExitInfo = { code: null, connectionLost: true };
    t.open(0).options.onExit(info);
    const { phase } = t.state();
    expect(phase.kind).toBe("ended");
    if (phase.kind === "ended") expect(phase.lost).toBe(true);
  });
});

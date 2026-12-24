import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { CommandError } from "../../ipc/error";
import type { OpenedTelnet, OpenTelnetSessionOptions } from "../../ipc/telnet";
import type { TerminalHandle } from "../terminal/handle";
import {
  initialTelnetState,
  telnetReducer,
  type TelnetAction,
  type TelnetState,
} from "./telnetConnection";
import { createTelnetController, NAME_TIMEOUT_MS, type TelnetIpc } from "./telnetController";

// O controlador importa os wrappers reais; o `invoke` nunca pode ser chamado nos testes.
vi.mock("@tauri-apps/api/core", () => ({
  invoke: () => Promise.reject(new Error("invoke não deveria ser chamado")),
  Channel: class {},
}));

const flush = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

const opened = (sessionId: number, description: string | null = null): OpenedTelnet => ({
  sessionId,
  address: "192.0.2.1",
  port: 23,
  hostId: 5,
  description,
  saveFailed: false,
});

interface Open {
  options: OpenTelnetSessionOptions;
  resolve: (value: OpenedTelnet) => void;
  reject: (error: CommandError) => void;
}

function montar() {
  let state: TelnetState = initialTelnetState("192.0.2.1");
  const dispatch = (action: TelnetAction) => {
    state = telnetReducer(state, action);
  };
  const opens: Open[] = [];
  const ipc = {
    openTelnetSession: vi.fn(
      (options: OpenTelnetSessionOptions) =>
        new Promise<OpenedTelnet>((resolve, reject) => opens.push({ options, resolve, reject })),
    ),
    closeSession: vi.fn(() => Promise.resolve()),
  } satisfies TelnetIpc;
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
  const onSaved = vi.fn();
  const controller = createTelnetController({
    address: "192.0.2.1",
    terminal,
    dispatch,
    onSaved,
    ipc,
  });
  const open = (index: number) => opens[index] as Open;
  return { controller, dispatch, ipc, terminal, opens, open, onSaved, state: () => state };
}

describe("createTelnetController", () => {
  it("conecta, avisa que é texto puro e liga o terminal sem pedir login", async () => {
    const t = montar();
    t.controller.start();
    expect(t.terminal.notice).toHaveBeenCalledWith(expect.stringContaining("texto puro"));
    t.open(0).resolve(opened(7, "SW-01"));
    await flush();
    expect(t.terminal.attach).toHaveBeenCalledWith(7);
    expect(t.terminal.focus).toHaveBeenCalled();
    expect(t.state()).toMatchObject({ description: "SW-01", hostId: 5 });
    expect(t.state().phase.kind).toBe("connected");
    expect(t.onSaved).toHaveBeenCalled();
  });

  it("fechar a aba enquanto conecta encerra a sessão que abrir depois", async () => {
    const t = montar();
    t.controller.start();
    t.controller.dispose();
    t.open(0).resolve(opened(7));
    await flush();
    expect(t.ipc.closeSession).toHaveBeenCalledWith(7);
    expect(t.terminal.attach).not.toHaveBeenCalled();
  });

  it("fechar a aba conectada encerra a sessão", async () => {
    const t = montar();
    t.controller.start();
    t.open(0).resolve(opened(7));
    await flush();
    t.controller.dispose();
    expect(t.ipc.closeSession).toHaveBeenCalledWith(7);
  });

  it("queda avisa e reconectar abre uma sessão nova; saída antiga é ignorada", async () => {
    const t = montar();
    t.controller.start();
    t.open(0).resolve(opened(7));
    await flush();
    t.open(0).options.onExit({ code: null, connectionLost: true });
    expect(t.state().phase).toEqual({ kind: "ended", lost: true });
    expect(t.terminal.detach).toHaveBeenCalled();

    t.controller.start();
    expect(t.opens).toHaveLength(2);
    t.open(0).options.onOutput(new Uint8Array([1]));
    expect(t.terminal.write).not.toHaveBeenCalled();
  });

  it("fim antes da resposta do open não deixa o terminal ligado", async () => {
    const t = montar();
    t.controller.start();
    t.open(0).options.onExit({ code: null, connectionLost: false });
    t.open(0).resolve(opened(7));
    await flush();
    expect(t.terminal.attach).not.toHaveBeenCalled();
    expect(t.state().phase).toEqual({ kind: "ended", lost: false });
  });

  describe("nome que o prompt não mostrou", () => {
    beforeEach(() => vi.useFakeTimers());
    afterEach(() => vi.useRealTimers());

    const conectar = async (description: string | null = null) => {
      const t = montar();
      t.controller.start();
      t.open(0).resolve(opened(7, description));
      await vi.advanceTimersByTimeAsync(0);
      return t;
    };

    it("pede o nome depois do tempo de login, uma vez só", async () => {
      const t = await conectar();
      expect(t.state().naming).toBeNull();
      await vi.advanceTimersByTimeAsync(NAME_TIMEOUT_MS);
      expect(t.state().naming).toEqual({ kind: "ask", suggestion: null });
    });

    it("não pede se já tem nome, se a faixa foi dispensada ou se a aba fechou", async () => {
      const comNome = await conectar("SW-01");
      const dispensada = await conectar();
      dispensada.open(0).options.onEvent({ type: "nameNeeded", suggestion: null });
      dispensada.dispatch({ type: "namingDone", name: null });
      const fechada = await conectar();
      fechada.controller.dispose();
      await vi.advanceTimersByTimeAsync(NAME_TIMEOUT_MS * 2);
      for (const t of [comNome, dispensada, fechada]) expect(t.state().naming).toBeNull();
    });
  });

  it("porta recusada vira falha", async () => {
    const t = montar();
    t.controller.start();
    t.open(0).reject({ kind: "refused", message: "conexão recusada pelo host" });
    await flush();
    expect(t.state().phase).toMatchObject({ kind: "failed", error: { kind: "refused" } });
  });

  it("prompt genérico pede o nome do cliente e a resposta vira o título", async () => {
    const t = montar();
    t.controller.start();
    t.open(0).resolve(opened(7));
    await flush();
    t.open(0).options.onEvent({ type: "nameNeeded", suggestion: null });
    expect(t.state().naming).toEqual({ kind: "ask", suggestion: null });
    t.open(0).options.onEvent({ type: "nameDetected", name: "CPE-01" });
    expect(t.state()).toMatchObject({ description: "CPE-01", naming: null });
  });
});

import { describe, expect, it, vi } from "vitest";

import type { CommandError } from "../../ipc/error";
import type { OpenSshSessionOptions, OpenedSsh, SshPrepared } from "../../ipc/ssh";
import type { TerminalHandle } from "../terminal/handle";
import { createSshController, type SshIpc } from "./sshController";
import { initialSshState, sshReducer, type SshAction, type SshState } from "./sshConnection";

// O controlador importa os wrappers reais; o `invoke` nunca pode ser chamado nos testes.
vi.mock("@tauri-apps/api/core", () => ({
  invoke: () => Promise.reject(new Error("invoke não deveria ser chamado")),
  Channel: class {},
}));

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (error: unknown) => void;
}

function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const flush = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

function prepared(overrides: Partial<SshPrepared> = {}): SshPrepared {
  return {
    address: "198.51.100.101",
    port: 22,
    hostId: 1,
    description: null,
    credential: null,
    needsLogin: false,
    suggestedUsername: "noc",
    legacyAlgorithms: false,
    ...overrides,
  };
}

function opened(sessionId = 7, overrides: Partial<OpenedSsh> = {}): OpenedSsh {
  return {
    sessionId,
    address: "198.51.100.101",
    port: 22,
    hostId: 1,
    description: null,
    saveFailed: false,
    ...overrides,
  };
}

const erro = (kind: CommandError["kind"], message = "x"): CommandError => ({ kind, message });

/** Monta o controlador com dublês; cada `openSshSession` fica pendente até o teste resolver. */
function montar(prepare: SshPrepared | CommandError = prepared()) {
  let state: SshState = initialSshState("198.51.100.101");
  const dispatch = (action: SshAction) => {
    state = sshReducer(state, action);
  };
  const opens: { options: OpenSshSessionOptions; result: Deferred<OpenedSsh> }[] = [];
  const ipc = {
    prepareSsh: vi.fn((): Promise<SshPrepared> =>
      "kind" in prepare && !("needsLogin" in prepare)
        ? Promise.reject(prepare)
        : Promise.resolve(prepare as SshPrepared),
    ),
    openSshSession: vi.fn((options: OpenSshSessionOptions) => {
      const result = deferred<OpenedSsh>();
      opens.push({ options, result });
      return result.promise;
    }),
    answerHostKey: vi.fn(() => Promise.resolve()),
    closeSession: vi.fn(() => Promise.resolve()),
  } satisfies SshIpc;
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
  const controller = createSshController({
    address: "198.51.100.101",
    terminal,
    dispatch,
    onSaved,
    ipc,
  });
  return { controller, ipc, terminal, opens, onSaved, state: () => state };
}

describe("createSshController", () => {
  it("com senha salva conecta direto e liga o terminal à sessão", async () => {
    const t = montar();
    t.controller.start();
    await flush();
    expect(t.opens).toHaveLength(1);
    expect(t.opens[0]?.options.login).toBeUndefined();
    expect(t.opens[0]?.options).toMatchObject({ cols: 80, rows: 24 });

    t.opens[0]?.result.resolve(opened(7, { description: "RT-01" }));
    await flush();
    expect(t.state().phase.kind).toBe("connected");
    expect(t.state().description).toBe("RT-01");
    expect(t.terminal.attach).toHaveBeenCalledWith(7);
    expect(t.onSaved).toHaveBeenCalled();
  });

  it("login salvo escolhido manda só o número da credencial, sem senha", async () => {
    const t = montar(prepared({ needsLogin: true }));
    t.controller.start();
    await flush();
    t.controller.useCredential({ id: 42, username: "noc", keyPath: null });
    await flush();
    expect(t.opens[0]?.options.credentialId).toBe(42);
    expect(t.opens[0]?.options.login).toBeUndefined();
    expect(t.state().phase.kind).toBe("connecting");
  });

  it("legado é perguntado durante a conexão e a resposta vai pelo mesmo id", async () => {
    const t = montar();
    t.controller.start();
    await flush();
    t.opens[0]?.options.onEvent({
      type: "legacyPrompt",
      promptId: 5,
      kind: "kex",
      known: false,
    });
    const phase = t.state().phase;
    expect(phase.kind === "connecting" && phase.legacyAsk).toEqual({
      promptId: 5,
      kind: "kex",
      known: false,
    });

    t.controller.answerHostKey(5, true);
    expect(t.ipc.answerHostKey).toHaveBeenCalledWith(5, true);
    const after = t.state().phase;
    expect(after.kind === "connecting" && after.legacyAsk).toBeFalsy();
    // Ninguém pediu login de novo: segue a mesma tentativa.
    expect(t.opens).toHaveLength(1);
  });

  it("sem senha salva pede login e conecta com o que foi digitado", async () => {
    const t = montar(prepared({ needsLogin: true }));
    t.controller.start();
    await flush();
    expect(t.state().phase).toEqual({ kind: "login", error: null });
    expect(t.state().username).toBe("noc");
    expect(t.opens).toHaveLength(0);

    t.controller.submitLogin({ username: "admin", password: "segredo", save: true });
    await flush();
    expect(t.opens[0]?.options.login).toEqual({
      username: "admin",
      password: "segredo",
      save: true,
    });
    expect(t.state().username).toBe("admin");
    // A senha não vai para o estado da tela.
    expect(JSON.stringify(t.state())).not.toContain("segredo");
  });

  it.each([
    ["authFailed", "Usuário ou senha incorretos."],
    ["savedPasswordRejected", "A senha salva foi recusada. Digite a senha atual."],
    [
      "keyRejected",
      "O equipamento não aceitou esta chave. Confira o usuário e se a chave pública está cadastrada nele.",
    ],
    ["loginRequired", null],
  ] as const)("%s volta para o login", async (kind, mensagem) => {
    const t = montar();
    t.controller.start();
    await flush();
    t.opens[0]?.result.reject(erro(kind));
    await flush();
    expect(t.state().phase).toEqual({ kind: "login", error: mensagem });
    expect(t.terminal.attach).not.toHaveBeenCalled();
  });

  it("chave SSH: erro do arquivo volta ao login com o caminho, sem guardar a senha dela", async () => {
    const t = montar(prepared({ needsLogin: true }));
    t.controller.start();
    await flush();
    const login = { username: "noc", password: "segredo", save: false, keyPath: "C:\\chaves\\id" };
    t.controller.submitLogin(login);
    await flush();
    expect(t.opens[0]?.options.login).toEqual(login);
    t.opens[0]?.result.reject({ ...erro("invalidKey"), message: "chave privada inválida" });
    await flush();
    expect(t.state().phase).toEqual({ kind: "login", error: "Chave privada inválida." });
    expect(t.state().keyPath).toBe("C:\\chaves\\id");
    expect(JSON.stringify(t.state())).not.toContain("segredo");

    t.controller.submitLogin({ username: "noc", password: "outra", save: false });
    await flush();
    expect(t.state().keyPath).toBeNull();
  });

  it.each([
    [null, "C:\\chaves\\id", "invalidKey"],
    [null, "C:\\chaves\\id", "keyRejected"],
    ["C:\\chaves\\id", null, "savedPasswordRejected"],
  ] as const)(
    "login salvo recusado reabre pedindo a senha certa (host %s, escolhido %s, %s)",
    async (doHost, escolhido, kind) => {
      const t = montar(prepared({ needsLogin: true }));
      t.controller.start();
      await flush();
      if (doHost) {
        t.controller.submitLogin({ username: "a", password: "", save: false, keyPath: doHost });
        await flush();
        t.opens[0]?.result.reject(erro("keyRejected"));
        await flush();
        expect(t.state().keyPath).toBe(doHost);
      }
      t.controller.useCredential({ id: 42, username: "outro", keyPath: escolhido });
      await flush();
      t.opens.at(-1)?.result.reject(erro(kind));
      await flush();
      expect(t.state().phase.kind).toBe("login");
      expect(t.state().keyPath).toBe(escolhido);
      expect(t.state().username).toBe("outro");
    },
  );

  it("host key mudada bloqueia, sem oferecer legado", async () => {
    const t = montar();
    t.controller.start();
    await flush();
    t.opens[0]?.result.reject(erro("hostKeyChanged"));
    await flush();
    expect(t.state().phase).toMatchObject({ kind: "failed", blocked: true, offerLegacy: false });
  });

  it("sem algoritmo em comum oferece legado, e tentar com legado manda legacyAlgorithms", async () => {
    const t = montar();
    t.controller.start();
    await flush();
    t.opens[0]?.result.reject(erro("noCommonAlgorithm"));
    await flush();
    expect(t.state().phase).toMatchObject({ kind: "failed", offerLegacy: true });

    t.controller.start({ legacy: true });
    await flush();
    expect(t.opens[1]?.options.legacyAlgorithms).toBe(true);
    expect(t.state().legacy).toBe(true);
  });

  it("legado pedido vale só para aquela tentativa: reconectar usa o salvo no host", async () => {
    const t = montar();
    t.controller.start({ legacy: true });
    await flush();
    expect(t.opens[0]?.options.legacyAlgorithms).toBe(true);
    t.opens[0]?.result.resolve(opened(7));
    await flush();
    t.opens[0]?.options.onExit({ code: null, connectionLost: true });

    // O usuário desligou o legado na árvore; "Reconectar" não pode religar.
    t.controller.start();
    await flush();
    expect(t.opens[1]?.options.legacyAlgorithms).toBeUndefined();
  });

  it("segunda pergunta na mesma conexão recusa a anterior", async () => {
    const t = montar();
    t.controller.start();
    await flush();
    const pergunta = (promptId: number) =>
      ({
        type: "hostKeyPrompt",
        promptId,
        address: "198.51.100.101",
        port: 22,
        algorithm: "ssh-ed25519",
        fingerprint: "SHA256:abc",
        previousFingerprint: null,
      }) as const;
    t.opens[0]?.options.onEvent(pergunta(1));
    t.opens[0]?.options.onEvent(pergunta(2));
    expect(t.ipc.answerHostKey).toHaveBeenCalledWith(1, false);
    expect(t.state().phase).toMatchObject({ hostKey: { promptId: 2 } });
  });

  it("pergunta de host key abre, é respondida uma vez e fecha", async () => {
    const t = montar();
    t.controller.start();
    await flush();
    const pergunta = {
      type: "hostKeyPrompt",
      promptId: 3,
      address: "198.51.100.101",
      port: 22,
      algorithm: "ssh-ed25519",
      fingerprint: "SHA256:abc",
      previousFingerprint: null,
    } as const;
    t.opens[0]?.options.onEvent(pergunta);
    expect(t.state().phase).toMatchObject({ kind: "connecting", hostKey: { promptId: 3 } });

    t.controller.answerHostKey(3, true);
    t.controller.answerHostKey(3, true);
    expect(t.ipc.answerHostKey).toHaveBeenCalledTimes(1);
    expect(t.ipc.answerHostKey).toHaveBeenCalledWith(3, true);
    expect(t.state().phase).toEqual({ kind: "connecting", hostKey: null });
  });

  it("fechar a aba durante a conexão recusa a host key e encerra a sessão que abrir depois", async () => {
    const t = montar();
    t.controller.start();
    await flush();
    t.opens[0]?.options.onEvent({
      type: "hostKeyPrompt",
      promptId: 9,
      address: "198.51.100.101",
      port: 22,
      algorithm: "ssh-ed25519",
      fingerprint: "SHA256:abc",
      previousFingerprint: null,
    });
    t.controller.dispose();
    expect(t.ipc.answerHostKey).toHaveBeenCalledWith(9, false);

    t.opens[0]?.result.resolve(opened(42));
    await flush();
    expect(t.ipc.closeSession).toHaveBeenCalledWith(42);
    expect(t.terminal.attach).not.toHaveBeenCalled();
  });

  it("pergunta que chega de uma tentativa antiga é recusada", async () => {
    const t = montar();
    t.controller.start();
    await flush();
    const antiga = t.opens[0];
    t.controller.start();
    await flush();
    antiga?.options.onEvent({
      type: "hostKeyPrompt",
      promptId: 5,
      address: "198.51.100.101",
      port: 22,
      algorithm: "ssh-ed25519",
      fingerprint: "SHA256:abc",
      previousFingerprint: null,
    });
    expect(t.ipc.answerHostKey).toHaveBeenCalledWith(5, false);
    expect(t.state().phase).toEqual({ kind: "connecting", hostKey: null });
  });

  it("queda de conexão termina com aviso e desliga o terminal", async () => {
    const t = montar();
    t.controller.start();
    await flush();
    t.opens[0]?.result.resolve(opened(7));
    await flush();
    t.opens[0]?.options.onExit({ code: null, connectionLost: true });
    expect(t.state().phase).toEqual({ kind: "ended", lost: true, code: null });
    expect(t.terminal.detach).toHaveBeenCalled();
    expect(t.terminal.notice).toHaveBeenLastCalledWith("conexão perdida");
  });

  it("fim que chega antes da resposta do open não deixa a aba como conectada", async () => {
    const t = montar();
    t.controller.start();
    await flush();
    t.opens[0]?.options.onExit({ code: 0, connectionLost: false });
    t.opens[0]?.result.resolve(opened(7));
    await flush();
    expect(t.state().phase).toEqual({ kind: "ended", lost: false, code: 0 });
    expect(t.terminal.attach).not.toHaveBeenCalled();
    expect(t.ipc.closeSession).toHaveBeenCalledWith(7);
  });

  it("nome detectado atualiza o título e avisa para recarregar a árvore", async () => {
    const t = montar();
    t.controller.start();
    await flush();
    t.opens[0]?.result.resolve(opened(7));
    await flush();
    t.onSaved.mockClear();
    t.opens[0]?.options.onEvent({ type: "nameDetected", name: "LAB-SSH-01" });
    expect(t.state().description).toBe("LAB-SSH-01");
    expect(t.onSaved).toHaveBeenCalledTimes(1);
  });

  it("prompt genérico pede nome; o nome real ou a resposta fecham a faixa", async () => {
    const t = montar();
    t.controller.start();
    await flush();
    // O evento pode chegar antes da resposta do `open`.
    t.opens[0]?.options.onEvent({ type: "nameNeeded", suggestion: null });
    t.opens[0]?.result.resolve(opened(7));
    await flush();
    expect(t.state()).toMatchObject({ naming: { kind: "ask" }, hostId: 1 });

    t.opens[0]?.options.onEvent({ type: "nameDetected", name: "RT-01" });
    expect(t.state()).toMatchObject({ naming: null, description: "RT-01" });

    t.opens[0]?.options.onEvent({ type: "nameDiffers", saved: "RT-01", detected: "RT-02" });
    expect(t.state().naming).toEqual({ kind: "differs", saved: "RT-01", detected: "RT-02" });
    expect(sshReducer(t.state(), { type: "namingDone", name: null })).toMatchObject({
      naming: null,
      description: "RT-01",
    });
    expect(sshReducer(t.state(), { type: "namingDone", name: "RT-02" }).description).toBe("RT-02");

    // Reconectar começa sem a faixa antiga.
    t.controller.start();
    expect(t.state().naming).toBeNull();
  });

  it("outro equipamento sempre pede login e só vale até o próximo 'tentar de novo'", async () => {
    const t = montar(prepared({ description: "Padaria", needsLogin: false }));
    t.controller.start({ replace: true });
    await flush();
    expect(t.state()).toMatchObject({ phase: { kind: "login" }, credential: null });
    expect(t.opens).toHaveLength(0);

    t.controller.submitLogin({ username: "noc", password: "x", save: false });
    await flush();
    expect(t.opens[0]?.options).toMatchObject({ replaceEquipment: true });
    expect(t.state().description).toBeNull();
    // Recusou a chave nova: a próxima tentativa é normal (e o backend volta a bloquear).
    t.opens[0]?.result.reject(erro("hostKeyNotTrusted"));
    await flush();
    t.controller.start();
    await flush();
    expect(t.opens[1]?.options.replaceEquipment).toBe(false);
    expect(t.opens[1]?.options.login).toBeUndefined();
  });

  it("erro no prepare vira falha com tentar de novo", async () => {
    const t = montar(erro("storeUnavailable", "banco indisponível"));
    t.controller.start();
    await flush();
    expect(t.state().phase).toMatchObject({
      kind: "failed",
      blocked: false,
      error: { kind: "storeUnavailable" },
    });
  });
});

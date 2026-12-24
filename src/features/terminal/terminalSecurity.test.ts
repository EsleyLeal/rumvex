import { describe, expect, it, vi } from "vitest";
import { BLOCKED_OSC, hardenParser, hardenedOptions, safeNotice } from "./terminalSecurity";

describe("hardenParser", () => {
  it("consome OSC 8 (links) e OSC 52 (clipboard)", () => {
    // Tipagem explícita para o `mock.calls` saber os argumentos (ident, callback).
    const registerOscHandler = vi.fn<
      (ident: number, callback: (data: string) => boolean) => { dispose: () => void }
    >(() => ({ dispose: () => undefined }));

    hardenParser({ parser: { registerOscHandler } });

    const registrados = registerOscHandler.mock.calls.map(([ident]) => ident);
    expect(registrados).toEqual([...BLOCKED_OSC]);
    expect(registrados).toEqual(expect.arrayContaining([8, 52]));
    // `true` = tratado: o handler padrão do xterm (que cria o link) não roda.
    for (const [, callback] of registerOscHandler.mock.calls) {
      expect(callback(";https://exemplo.invalid")).toBe(true);
    }
  });
});

describe("hardenedOptions", () => {
  it("linkHandler nunca abre nada e o log do xterm fica desligado", () => {
    const open = vi.fn();
    vi.stubGlobal("window", { open, location: { href: "" } });
    try {
      hardenedOptions.linkHandler?.activate(
        {} as MouseEvent,
        "https://exemplo.invalid",
        {} as never,
      );
      expect(open).not.toHaveBeenCalled();
    } finally {
      vi.unstubAllGlobals();
    }
    expect(hardenedOptions.linkHandler).not.toBeNull();
    expect(hardenedOptions.logLevel).toBe("off");
  });
});

describe("safeNotice", () => {
  it("troca caracteres de controle por ?", () => {
    expect(safeNotice("erro\x1b]8;;https://x\x07clique")).toBe("erro?]8;;https://x?clique");
    expect(safeNotice("a\r\nb\u009bc")).toBe("a??b?c");
  });

  it("mantém acentos e limita o tamanho", () => {
    expect(safeNotice("sessão não encontrada")).toBe("sessão não encontrada");
    const longo = safeNotice("x".repeat(500));
    expect(longo).toHaveLength(201);
    expect(longo.endsWith("…")).toBe(true);
  });
});

import { describe, expect, it } from "vitest";

import type { ImportInfo } from "../../ipc/hosts";
import { decodeCsv, importSummary } from "./importCsv";

const info = (partes: Partial<ImportInfo>): ImportInfo => ({
  created: 0,
  telnet: 0,
  existing: 0,
  foldersCreated: 0,
  shortcuts: 0,
  issues: [],
  ...partes,
});

describe("decodeCsv", () => {
  it("lê UTF-8 e, se não for, o Windows-1252 do Excel", () => {
    const utf8 = new TextEncoder().encode("CAFÉ");
    expect(decodeCsv(utf8.buffer)).toBe("CAFÉ");
    const ansi = new Uint8Array([0x43, 0x41, 0x46, 0xc9]);
    expect(decodeCsv(ansi.buffer)).toBe("CAFÉ");
  });
});

describe("importSummary", () => {
  it("mostra novos, existentes e Telnet", () => {
    expect(
      importSummary(info({ created: 245, foldersCreated: 125, existing: 2, telnet: 35 })),
    ).toEqual([
      "245 hosts novos e 125 pastas novas.",
      "2 hosts já cadastrados ficam como estão: nome, pasta e login não mudam.",
      "35 dos novos são Telnet (texto puro, sem criptografia).",
    ]);
  });

  it("singular e arquivo sem novidade", () => {
    expect(importSummary(info({ created: 1 }))).toEqual(["1 host novo."]);
    expect(importSummary(info({ existing: 1 }))).toEqual([
      "Nenhum host novo neste arquivo.",
      "1 host já cadastrado fica como está: nome, pasta e login não mudam.",
    ]);
  });
});

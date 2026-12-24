import { describe, expect, it } from "vitest";

import { closingWarning } from "./UpdateBanner";
import { progressLabel } from "./useUpdates";

describe("atualização", () => {
  it("avisa quantas abas vão fechar", () => {
    expect(closingWarning(0)).toMatch(/fechar e abrir de novo/);
    expect(closingWarning(1)).toMatch(/^1 aba aberta será encerrada/);
    expect(closingWarning(3)).toMatch(/^3 abas abertas serão encerradas/);
  });

  it("progresso", () => {
    expect(progressLabel(null)).toBe("Preparando…");
    expect(progressLabel({ kind: "downloading", percent: null })).toBe("Baixando…");
    expect(progressLabel({ kind: "downloading", percent: 42 })).toBe("Baixando… 42%");
    expect(progressLabel({ kind: "installing" })).toMatch(/Instalando/);
  });
});

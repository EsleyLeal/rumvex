import { describe, expect, it } from "vitest";

import { filePasswordProblem, importSummary } from "./CredentialsTransfer";

describe("filePasswordProblem", () => {
  it("exige 8 caracteres e as duas iguais", () => {
    expect(filePasswordProblem("curta", "curta")).toMatch(/12 caracteres/);
    expect(filePasswordProblem("senha-boa", "senha-boa")).toMatch(/12 caracteres/);
    expect(filePasswordProblem("cavalo azul pedra", "cavalo azul pedr")).toMatch(/não são iguais/);
    expect(filePasswordProblem("cavalo azul pedra", "cavalo azul pedra")).toBeNull();
  });
});

describe("importSummary", () => {
  it("diz o que entrou e o que ficou como estava", () => {
    expect(importSummary({ created: ["Cisco"], existing: ["NOC"], invalid: [] })).toMatch(
      /^Importadas: Cisco\. Já existiam aqui \(ficaram como estavam\): NOC\. Apague o arquivo/,
    );
    expect(importSummary({ created: [], existing: [], invalid: [] })).toMatch(/não tinha/);
  });
});

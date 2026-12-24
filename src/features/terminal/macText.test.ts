import { describe, expect, it } from "vitest";

import { findMacs, macFormats } from "./macText";

const textos = (line: string) => findMacs(line).map((m) => m.text);

describe("findMacs", () => {
  it("acha os formatos de Cisco, Huawei, Linux e Windows com a posição certa", () => {
    expect(findMacs("  100    286f.b90a.bcde    DYNAMIC     Gi0/1")).toEqual([
      { index: 9, text: "286f.b90a.bcde" },
    ]);
    expect(textos("286f-b90a-bcde 100/-  GE0/0/1  dynamic")).toEqual(["286f-b90a-bcde"]);
    expect(textos("link/ether 28:6F:B9:0A:BC:DE brd ff:ff:ff:ff:ff:ff")).toEqual([
      "28:6F:B9:0A:BC:DE",
      "ff:ff:ff:ff:ff:ff",
    ]);
    expect(textos("Endereço Físico . . : 28-6F-B9-0A-BC-DE")).toEqual(["28-6F-B9-0A-BC-DE"]);
  });

  it("aceita ponto final e parênteses em volta", () => {
    expect(textos("o MAC é 286f.b90a.bcde.")).toEqual(["286f.b90a.bcde"]);
    expect(textos("(28:6f:b9:0a:bc:de)")).toEqual(["28:6f:b9:0a:bc:de"]);
  });

  it.each([
    "fe80::286f:b9ff:fe0a:bcde",
    "2001:db8:0:0:0:0:0:1",
    "12:34:56",
    "28:6f:b9-0a:bc:de",
    "286f.b90a.bcde.0001",
    "a286f.b90a.bcde",
    "286f.b90a.bcdef",
    "28:6f:b9:0a:bc:de:01",
    "sha 0123456789abcdef0123",
    "192.168.100.200",
    "2026-12-16 22:50:01",
  ])("não confunde %j com MAC", (line) => {
    expect(findMacs(line)).toEqual([]);
  });

  it("limita a quantidade por linha", () => {
    expect(findMacs("0000.0c12.3456 ".repeat(200))).toHaveLength(64);
  });
});

describe("macFormats", () => {
  it("converte entre os formatos", () => {
    const esperado = {
      standard: "28:6f:b9:0a:bc:de",
      cisco: "286f.b90a.bcde",
      huawei: "286f-b90a-bcde",
    };
    for (const mac of ["286F.B90A.BCDE", "28-6f-b9-0a-bc-de", "28:6f:b9:0a:bc:de"]) {
      expect(macFormats(mac)).toEqual(esperado);
    }
    expect(macFormats("nao")).toBeNull();
  });
});

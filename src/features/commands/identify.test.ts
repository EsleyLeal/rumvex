import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { forgetVendor, identifyVendor, rememberedVendor, rememberVendor } from "./identify";

const sure = (vendor: string) => ({ vendor, sure: true });

describe("identificar o fabricante", () => {
  it("prompt que só um fabricante usa", () => {
    for (const [line, vendor] of [
      ["[noc@RTR-LAB-01] >", "mikrotik"],
      ["noc@RTR-LAB-01>", "juniper-junos"],
      ["noc@RTR-LAB-01:~$", "edgeos"],
      ["OLT-LAB-01(config-if-gpon-0/1)#", "huawei-olt"],
      ["*A:RTR-LAB-01#", "nokia-sros"],
      ["*A:RTR-LAB-01>config>router#", "nokia-sros"],
      ["FW-LAB-01 #", "fortinet"],
      ["FW-LAB-01 (global) $", "fortinet"],
      ["intelbras-olt>", "intelbras-8820i"],
      ["SW-LAB-01_config#", "intelbras-22"],
      ["SW-LAB-01_config_g0/1#", "intelbras-22"],
      ["GPON(config-if-gpon-0/1)#", "intelbras-g16"],
      ["Admin\\gpononu#", "fiberhome"],
      ["Admin(config-if-pon-1/1/15)#", "fiberhome"],
    ] as const)
      expect(identifyVendor(null, line, ""), line).toEqual(sure(vendor));
    expect(identifyVendor("extreme-exos", "SW-LAB-01.1 #", "")).toEqual(sure("extreme-exos"));
    expect(identifyVendor("huawei-vrp", "<RTR-LAB-01>", "")).toEqual(sure("huawei-vrp"));
    expect(identifyVendor(null, "PS C:\\>", "")).toBeNull();
  });

  it("`NOME#` serve para vários: decide pela apresentação na tela, senão é palpite", () => {
    const at = (screen: string) => identifyVendor("cisco-ios", "SW-LAB-01#", screen);
    expect(at("DATACOM - DmOS")).toEqual(sure("datacom"));
    expect(at("ZXA10 C320 Software")).toEqual(sure("zte-olt"));
    expect(at("Cisco IOS XR Software, Version")).toEqual(sure("cisco-iosxr"));
    expect(at("Cisco IOS Software, C2960")).toEqual(sure("cisco-ios"));
    expect(at("")).toEqual({ vendor: "cisco-ios", sure: false });
    // Vizinhos de marcas diferentes na tela não provam nada.
    expect(at("Cisco IOS Software\nDmOS")).toEqual({ vendor: "cisco-ios", sure: false });
  });

  it("Intelbras: a versão na tela separa as linhas com comandos diferentes", () => {
    const at = (screen: string) => identifyVendor("cisco-ios", "INTELBRAS#", screen);
    expect(at("INTELBRAS Software, Version 2.2.0D Build 12345")).toEqual(sure("intelbras-22"));
    // Aviso de entrada; o SG 1002 MR sem "L2+" é de outra linha.
    expect(at("Welcome to Intelbras S/A SG 1002 MR L2+ Ethernet Switch")).toEqual(
      sure("intelbras-22"),
    );
    expect(at("Intelbras SG 1002 MR")).toEqual({ vendor: "intelbras", sure: false });
    expect(at("INTELBRAS")).toEqual({ vendor: "intelbras", sure: false });
    expect(at("")).toEqual({ vendor: "intelbras", sure: false });
  });

  it("texto na tela não vence o prompt próprio", () => {
    expect(identifyVendor("huawei-vrp", "<RTR-LAB-01>", "Cisco IOS Software")).toEqual(
      sure("huawei-vrp"),
    );
  });
});

describe("fabricante lembrado", () => {
  beforeEach(() => {
    const data = new Map<string, string>();
    vi.stubGlobal("localStorage", {
      getItem: (k: string) => data.get(k) ?? null,
      setItem: (k: string, v: string) => data.set(k, v),
      removeItem: (k: string) => data.delete(k),
    });
  });
  afterEach(() => vi.unstubAllGlobals());
  it("lembra por equipamento e ignora valor desconhecido", () => {
    rememberVendor(7, "datacom");
    expect(rememberedVendor(7)).toBe("datacom");
    expect(rememberedVendor(8)).toBeNull();
    expect(rememberedVendor(null)).toBeNull();
    forgetVendor(7);
    expect(rememberedVendor(7)).toBeNull();
    localStorage.setItem("rumvex.commandVendor.7", "toString");
    expect(rememberedVendor(7)).toBeNull();
  });
});

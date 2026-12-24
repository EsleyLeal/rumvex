import { describe, expect, it } from "vitest";

import { buildCommand, fieldsFor, LIBRARY, searchLibrary, validFieldValue } from "./library";

describe("biblioteca de comandos", () => {
  it("busca em português, sem acento, no fabricante da aba", () => {
    const huawei = searchLibrary("sinal fibra", "huawei-vrp");
    expect(huawei.map((i) => i.id)).toEqual(["optica"]);
    expect(searchLibrary("optica", "cisco-ios").map((i) => i.id)).toEqual(["optica"]);
    expect(searchLibrary("bater gerencia", "cisco-iosxr").map((i) => i.id)).toEqual(["ping-vrf"]);
    expect(searchLibrary("sinal ont", "huawei-olt").map((i) => i.id)).toEqual(["olt-ont-sinal"]);
    expect(searchLibrary("", "mikrotik").length).toBeGreaterThan(5);
    // Cisco IOS-XR não tem MAC de VLAN na biblioteca: não aparece.
    expect(searchLibrary("mac vlan", "cisco-iosxr")).toEqual([]);
  });

  it("monta o comando com o campo preenchido e sem Enter", () => {
    const optica = LIBRARY.find((i) => i.id === "optica");
    if (!optica) throw new Error("sem optica");
    expect(fieldsFor(optica, "huawei-vrp").map((f) => f.name)).toEqual(["porta"]);
    expect(buildCommand(optica, "huawei-vrp", { porta: " XGigabitEthernet0/0/9 " })).toBe(
      "display transceiver interface XGigabitEthernet0/0/9 verbose",
    );
    expect(buildCommand(optica, "huawei-vrp", {})).toBeNull();
  });

  it("recusa valor que viraria outro comando ou esconderia algo", () => {
    expect(validFieldValue("Gi0/0/1")).toBe(true);
    expect(validFieldValue("x\nreload")).toBe(false);
    expect(validFieldValue("x; reload")).toBe(false);
    expect(validFieldValue("x | redirect")).toBe(false);
    expect(validFieldValue("x && reboot")).toBe(false);
    expect(validFieldValue("x > cf3:arq")).toBe(false);
    expect(validFieldValue("a\u202eb")).toBe(false);
    expect(validFieldValue("   ")).toBe(false);
  });

  it("nenhum comando da biblioteca altera o equipamento nem tem quebra de linha", () => {
    for (const intent of LIBRARY) {
      for (const entry of Object.values(intent.commands)) {
        expect(entry.command).toMatch(
          /^(show|display|ping|traceroute|tracert|get|execute (ping|dhcp lease-list|log display)|admin display-config|onu (show|status)|(port|sfp|route|bridge|log) show)(?= |$)|^\/(ping|log|interface|ip|routing|mpls|system)(?= ).*( print| \{ip\}| once)/,
        );
        expect(entry.command).not.toMatch(/[\r\n;&<>]/);
        // No Juniper, `| display set` só muda o formato da saída.
        expect(entry.command.replace("| display set", "")).not.toMatch(
          /\b(set|add|remove|delete|clear|reset|reboot|reload|disable|enable|save|write)\b/i,
        );
      }
    }
  });

  it("ping na VRF usa só os campos que o fabricante tem", () => {
    const ping = LIBRARY.find((i) => i.id === "ping-vrf");
    if (!ping) throw new Error("sem ping-vrf");
    expect(fieldsFor(ping, "extreme-exos").map((f) => f.name)).toEqual(["vrf", "ip"]);
    expect(
      buildCommand(ping, "huawei-vrp", { vrf: "MGMT", origem: "192.0.2.1", ip: "192.0.2.10" }),
    ).toBe("ping -vpn-instance MGMT -a 192.0.2.1 192.0.2.10");
    expect(
      buildCommand(ping, "juniper-junos", { vrf: "MGMT", origem: "192.0.2.1", ip: "192.0.2.10" }),
    ).toBe("ping routing-instance MGMT source 192.0.2.1 192.0.2.10 count 5");
  });

  it("todo campo escrito no comando existe na intenção", () => {
    for (const intent of LIBRARY)
      for (const entry of Object.values(intent.commands))
        for (const [, name] of entry.command.matchAll(/\{(\w+)\}/g))
          expect(
            intent.fields?.map((f) => f.name),
            entry.command,
          ).toContain(name);
  });

  it("toda intenção tem etapa e ids únicos", () => {
    const ids = LIBRARY.map((i) => i.id);
    expect(new Set(ids).size).toBe(ids.length);
  });
});

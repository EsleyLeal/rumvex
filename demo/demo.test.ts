import { describe, expect, it } from "vitest";

import { detectVendor } from "../src/features/terminal/highlight/profiles";
import { DEVICES } from "./devices";
import { handle } from "./mock";
import { DemoShell, findCommand } from "./shell";

const cisco = DEVICES["192.0.2.11"]!;

function run(input: string) {
  let out = "";
  let exits = 0;
  const shell = new DemoShell(cisco, { output: (t) => (out += t), exit: () => exits++ });
  shell.start();
  out = "";
  shell.input(input);
  return { out, exits };
}

describe("dados da demonstração", () => {
  it("só usa IPs de documentação (RFC 5737), máscaras e loopback", () => {
    const ips = JSON.stringify(DEVICES).match(/\b\d{1,3}(?:\.\d{1,3}){3}\b/g) ?? [];
    expect(ips.length).toBeGreaterThan(10);
    const allowed = /^(192\.0\.2|198\.51\.100|203\.0\.113)\.|^255\.|^127\.0\.0\.1$/;
    expect(ips.filter((ip) => !allowed.test(ip))).toEqual([]);
  });

  it("o Rumvex reconhece o fabricante pelo prompt", () => {
    const vendor = (ip: string) => detectVendor(DEVICES[ip]!.prompt);
    expect(vendor("192.0.2.1")).toBe("cisco-iosxr");
    expect(vendor("192.0.2.11")).toBe("cisco-ios");
    expect(vendor("192.0.2.12")).toBe("huawei-vrp");
    expect(vendor("198.51.100.21")).toBe("extreme-exos");
  });
});

describe("terminal da demonstração", () => {
  it("aceita comando abreviado", () => {
    expect(findCommand(cisco, "sh ip int br")).toBe("show ip interface brief");
    expect(findCommand(cisco, "naoexiste")).toBeNull();
    expect(run("sh arp\r").out).toContain("0000.5e00.010a");
  });

  it("apaga, repete o último comando e sai", () => {
    expect(run("shx\x7fow arp\r").out).toContain("Hardware Addr");
    expect(run("exit\r").exits).toBe(1);
  });
});

describe("backend simulado", () => {
  it("recusa endereço fora da lista (ninguém digita senha real aqui)", () => {
    expect(() => handle("ssh_prepare", { address: "203.0.113.77" })).toThrow();
  });

  it("recusa o que grava ou exporta", () => {
    for (const command of ["credential_create", "credentials_export", "hosts_import"])
      expect(() => handle(command, {})).toThrow();
  });
});

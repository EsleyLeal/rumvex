import { describe, expect, it } from "vitest";
import { formatTarget, parseTarget, sshTitle } from "./target";

describe("parseTarget", () => {
  it("aceita IP, nome e porta", () => {
    expect(parseTarget(" 192.0.2.33 ")).toEqual({ ok: true, address: "192.0.2.33" });
    expect(parseTarget("rt01.lab")).toEqual({ ok: true, address: "rt01.lab" });
    expect(parseTarget("127.0.0.1:2222")).toEqual({ ok: true, address: "127.0.0.1", port: 2222 });
  });

  it("aceita IPv6 puro e com porta entre colchetes", () => {
    expect(parseTarget("2001:db8::1")).toEqual({ ok: true, address: "2001:db8::1" });
    expect(parseTarget("[2001:db8::1]:22")).toEqual({
      ok: true,
      address: "2001:db8::1",
      port: 22,
    });
    expect(parseTarget("[2001:db8::1]")).toEqual({ ok: true, address: "2001:db8::1" });
  });

  it.each([
    "",
    "   ",
    "a b",
    "host:",
    "host:0",
    "host:65536",
    "host:22a",
    ":22",
    "[2001:db8::1]22",
    "[]:22",
    "root@192.0.2.33",
    "host\u001b[31m",
    "198.51.100.101\u202egnp.exe",
    "198.51.100.101\u200b",
    "roteador-são-paulo",
    "-oProxyCommand=x",
    "host;rm",
    "x".repeat(256),
  ])("recusa %j", (entrada) => {
    expect(parseTarget(entrada).ok).toBe(false);
  });
});

describe("títulos", () => {
  it("omite a porta 22 e põe colchetes no IPv6", () => {
    expect(formatTarget("198.51.100.101", 22)).toBe("198.51.100.101");
    expect(formatTarget("198.51.100.101", undefined)).toBe("198.51.100.101");
    expect(formatTarget("198.51.100.101", 2222)).toBe("198.51.100.101:2222");
    expect(formatTarget("2001:db8::1", 2222)).toBe("[2001:db8::1]:2222");
  });

  it("junta endereço e nome", () => {
    expect(sshTitle("192.0.2.33", 22, "RTR-LAB-01")).toBe("192.0.2.33 · RTR-LAB-01");
    expect(sshTitle("192.0.2.33", 22, null)).toBe("192.0.2.33");
  });
});

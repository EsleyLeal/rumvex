import { describe, expect, it } from "vitest";

import { findIpv4 } from "./ipText";

const ips = (line: string) => findIpv4(line).map((m) => m.text);

describe("IPs na saída do terminal", () => {
  it("next-hop, rota e route distinguisher", () => {
    expect(ips("    192.0.2.65, from 192.0.2.253")).toEqual(["192.0.2.65", "192.0.2.253"]);
    expect(ips("Routing entry for 198.51.100.224/30")).toEqual(["198.51.100.224"]);
    expect(ips("Route Distinguisher: 192.0.2.65:1019")).toEqual(["192.0.2.65"]);
    expect(ips("via 203.0.113.9.")).toEqual(["203.0.113.9"]);
  });

  it("posição na linha", () => {
    expect(findIpv4("a 192.0.2.1")).toEqual([{ index: 2, text: "192.0.2.1" }]);
  });

  it("não pega pedaço de OID, versão, IPv6 nem octeto inválido", () => {
    expect(ips("oid 1.3.6.1.2.1.1")).toEqual([]);
    expect(ips("Version 15.2.4.5.1")).toEqual([]);
    expect(ips("::ffff:192.0.2.1")).toEqual([]);
    expect(ips("256.1.1.1 e 192.0.2.300")).toEqual([]);
    expect(ips("abc192.0.2.1")).toEqual([]);
    expect(ips("1192.0.2.1")).toEqual([]);
  });

  it("linha gigante tem teto", () => {
    expect(findIpv4("192.0.2.1 ".repeat(500))).toHaveLength(64);
  });
});

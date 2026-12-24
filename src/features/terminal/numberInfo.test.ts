import { describe, expect, it } from "vitest";

import { asnInfo, findAsns, ipv4Info } from "./numberInfo";

describe("significado de IPs", () => {
  it("classifica as faixas especiais pelas RFCs", () => {
    expect(ipv4Info("10.1.2.3")?.label).toBe("IP privado");
    expect(ipv4Info("172.31.255.255")?.label).toBe("IP privado");
    expect(ipv4Info("172.32.0.1")).toBeNull();
    expect(ipv4Info("192.168.0.1")?.source).toBe("RFC 1918");
    expect(ipv4Info("100.64.0.1")?.label).toBe("IP de CGNAT (compartilhado)");
    expect(ipv4Info("100.128.0.1")).toBeNull();
    expect(ipv4Info("192.0.2.10")?.label).toBe("IP de documentação");
    expect(ipv4Info("203.0.113.5")?.source).toBe("RFC 5737");
    expect(ipv4Info("127.0.0.1")?.label).toBe("Loopback");
    expect(ipv4Info("169.254.10.1")?.label).toBe("IP link-local");
    expect(ipv4Info("224.0.0.5")?.label).toBe("IP multicast");
    expect(ipv4Info("255.255.255.255")?.label).toBe("Broadcast limitado");
    expect(ipv4Info("8.8.8.8")).toBeNull();
    expect(ipv4Info("300.1.1.1")).toBeNull();
  });
});

describe("significado de AS", () => {
  it("classifica as faixas especiais pelas RFCs", () => {
    expect(asnInfo(65001)?.label).toBe("AS privado");
    expect(asnInfo(4200000001)?.label).toBe("AS privado");
    expect(asnInfo(64500)?.label).toBe("AS de documentação");
    expect(asnInfo(65540)?.label).toBe("AS de documentação");
    expect(asnInfo(23456)?.label).toBe("AS_TRANS");
    expect(asnInfo(0)?.source).toBe("RFC 7607");
    expect(asnInfo(65535)?.label).toBe("AS reservado");
    expect(asnInfo(15169)).toBeNull();
    expect(asnInfo(4294967296)).toBeNull();
  });

  it("acha o AS só quando está escrito como AS", () => {
    const line = "neighbor 192.0.2.2 remote-as 65001 ; AS64500 ; Local AS number : 4200000001";
    expect(findAsns(line).map((m) => m.asn)).toEqual([65001, 64500, 4200000001]);
    const [first] = findAsns("peer-as 65010;");
    expect(first && "peer-as 65010;".slice(first.index, first.index + first.text.length)).toBe(
      "65010",
    );
    // Número solto, palavra que termina em "as" e versão não contam.
    expect(findAsns("Gi0/0/1 65001 up")).toEqual([]);
    expect(findAsns("has 65001 entries")).toEqual([]);
    expect(findAsns("AS 15.2")).toEqual([]);
  });
});

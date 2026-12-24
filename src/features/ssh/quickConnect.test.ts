import { describe, expect, it } from "vitest";

import type { HostInfo, SessionsTree } from "../../ipc/hosts";
import { quickSuggestions, resolveQuickConnect } from "./quickConnect";

function host(
  id: number,
  address: string,
  description: string | null,
  port = 22,
  protocol: HostInfo["protocol"] = "ssh",
): HostInfo {
  return {
    id,
    address,
    port,
    protocol,
    credentialId: null,
    folderId: null,
    description,
    descriptionSource: description ? "prompt" : null,
    lastUsedAt: null,
    legacyAlgorithms: false,
    previousDescription: null,
    position: null,
  };
}

const tree: SessionsTree = {
  folders: [],
  credentials: [],
  credentialGroups: [],
  shortcuts: [],
  hosts: [
    host(1, "192.0.2.33", "RTR-LAB-01"),
    host(2, "198.51.100.101", "OLT-01"),
    host(3, "198.51.100.102", "OLT-01", 2222),
    host(4, "192.0.2.203", null),
  ],
};

describe("resolveQuickConnect", () => {
  it("nome salvo conecta no IP do host, sem diferenciar maiúsculas", () => {
    for (const texto of ["RTR-LAB-01", " rtr-lab-01 "]) {
      const r = resolveQuickConnect(texto, tree);
      expect(r).toMatchObject({ kind: "host", host: { id: 1, address: "192.0.2.33" } });
    }
  });

  it("IP digitado nunca é desviado por um host com nome igual ao IP", () => {
    const falso: SessionsTree = {
      ...tree,
      hosts: [
        host(9, "198.51.100.9", "192.0.2.1"),
        host(10, "198.51.100.9", "192.0.2.1:22"),
        host(11, "198.51.100.9", "2001:db8::1"),
      ],
    };
    for (const ip of ["192.0.2.1", "192.0.2.1:22", "2001:db8::1"]) {
      const r = resolveQuickConnect(ip, falso);
      expect(r.kind).toBe("target");
      if (r.kind === "target") expect(r.target.address).not.toBe("198.51.100.9");
    }
  });

  it("nome repetido pede para escolher", () => {
    const r = resolveQuickConnect("olt-01", tree);
    expect(r.kind).toBe("choose");
    if (r.kind === "choose") expect(r.hosts.map((h) => h.id)).toEqual([2, 3]);
  });

  it("sem nome salvo vale o endereço digitado (IP ou DNS)", () => {
    expect(resolveQuickConnect("10.9.9.9:2222", tree)).toEqual({
      kind: "target",
      target: { address: "10.9.9.9", port: 2222, protocol: "ssh" },
    });
    expect(resolveQuickConnect("rt99.lab", tree)).toMatchObject({ kind: "target" });
    expect(resolveQuickConnect("rt99.lab", null)).toMatchObject({ kind: "target" });
  });

  describe("protocolo", () => {
    const misto: SessionsTree = {
      ...tree,
      hosts: [
        host(1, "192.0.2.1", "SW-01", 23, "telnet"),
        host(2, "192.0.2.2", "RT-01"),
        host(3, "192.0.2.3", null),
        host(4, "192.0.2.3", null, 23, "telnet"),
        host(5, "192.0.2.4", null, 2222),
      ],
    };
    const protocolo = (texto: string, choice: Parameters<typeof resolveQuickConnect>[2]) => {
      const r = resolveQuickConnect(texto, misto, choice);
      return r.kind === "target" ? r.target.protocol : r.kind;
    };

    it("Enter usa o protocolo salvo do IP, mesmo que o último tenha sido outro", () => {
      expect(protocolo("192.0.2.1", { fallback: "ssh" })).toBe("telnet");
      // Host salvo como SSH nunca cai para texto puro sozinho.
      expect(protocolo("192.0.2.2", { fallback: "telnet" })).toBe("ssh");
    });

    it("IP salvo nos dois, ou com SSH em outra porta, não cai para Telnet sozinho", () => {
      expect(protocolo("192.0.2.3", { fallback: "telnet" })).toBe("ssh");
      expect(protocolo("192.0.2.4", { fallback: "telnet" })).toBe("ssh");
      expect(protocolo("192.0.2.3:23", { fallback: "ssh" })).toBe("telnet");
    });

    it("sem a árvore carregada, Enter nunca usa Telnet", () => {
      const r = resolveQuickConnect("192.0.2.2", null, { fallback: "telnet" });
      expect(r).toMatchObject({ kind: "target", target: { protocol: "ssh" } });
    });

    it("mesmo nome em SSH e Telnet: o botão clicado desempata", () => {
      const iguais: SessionsTree = {
        ...tree,
        hosts: [host(1, "192.0.2.1", "SW-01"), host(2, "192.0.2.1", "SW-01", 23, "telnet")],
      };
      const abrir = (explicit?: "ssh" | "telnet") =>
        resolveQuickConnect("sw-01", iguais, { explicit, fallback: "telnet" });
      expect(abrir("ssh")).toMatchObject({ kind: "host", host: { id: 1 } });
      expect(abrir("telnet")).toMatchObject({ kind: "host", host: { id: 2 } });
      expect(abrir()).toMatchObject({ kind: "choose" });
    });

    it("IP novo usa o último escolhido; porta 22/23 decide", () => {
      expect(protocolo("192.0.2.99", { fallback: "ssh" })).toBe("ssh");
      expect(protocolo("192.0.2.99", { fallback: "telnet" })).toBe("telnet");
      expect(protocolo("192.0.2.99:22", { fallback: "telnet" })).toBe("ssh");
      expect(protocolo("192.0.2.99:23", { fallback: "ssh" })).toBe("telnet");
    });

    it("clicar no botão vale mais que o salvo, inclusive por nome", () => {
      expect(protocolo("192.0.2.2", { explicit: "telnet", fallback: "ssh" })).toBe("telnet");
      expect(resolveQuickConnect("rt-01", misto, { explicit: "telnet", fallback: "ssh" })).toEqual({
        kind: "target",
        target: { address: "192.0.2.2", port: undefined, protocol: "telnet" },
      });
      expect(protocolo("rt-01", { explicit: "ssh", fallback: "telnet" })).toBe("host");
    });
  });

  it("texto inválido devolve o erro do parser", () => {
    expect(resolveQuickConnect("a b", tree)).toMatchObject({ kind: "error" });
    expect(resolveQuickConnect("", tree)).toMatchObject({ kind: "error" });
  });
});

describe("quickSuggestions", () => {
  it("lista os hosts com nome, em ordem, e filtra por nome ou IP", () => {
    expect(quickSuggestions(tree).map((h) => h.id)).toEqual([2, 3, 1]);
    expect(quickSuggestions(tree, "rtr-lab").map((h) => h.id)).toEqual([1]);
    expect(quickSuggestions(tree, "198.51.100.102").map((h) => h.id)).toEqual([3]);
    expect(quickSuggestions(tree, "nada")).toEqual([]);
    expect(quickSuggestions(null)).toEqual([]);
  });
});

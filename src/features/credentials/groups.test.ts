import { describe, expect, it } from "vitest";

import type { CredentialInfo } from "../../ipc/hosts";
import { copyName, groupCredentials, groupIdOf, groupOptions, NO_GROUP_NAME } from "./groups";

const cred = (id: number, name: string, groupId: number | null): CredentialInfo => ({
  id,
  name,
  username: "noc",
  hasPassword: true,
  keyPath: null,
  hasEnable: false,
  telnet: true,
  afterLogin: null,
  groupId,
});

const grupos = [
  { id: 2, name: "OLT" },
  { id: 1, name: "Cisco" },
  { id: 3, name: "Vazio" },
];

describe("groupCredentials", () => {
  const logins = [cred(1, "b", 2), cred(2, "A", 2), cred(3, "solto", null), cred(4, "orfão", 99)];

  it("separa por grupo, em ordem de nome, com Sem grupo no fim", () => {
    const s = groupCredentials(logins, grupos);
    expect(s.map((x) => x.name)).toEqual(["OLT", NO_GROUP_NAME]);
    expect(s[0]?.credentials.map((c) => c.name)).toEqual(["A", "b"]);
    // Grupo que sumiu cai em Sem grupo.
    expect(s[1]?.credentials.map((c) => c.id)).toEqual([4, 3]);
  });

  it("mantém grupos vazios só quando pedido", () => {
    const s = groupCredentials([cred(1, "a", null)], grupos, true);
    expect(s.map((x) => x.name)).toEqual(["Cisco", "OLT", "Vazio", NO_GROUP_NAME]);
    expect(groupCredentials([], grupos, true).map((x) => x.name)).toEqual([
      "Cisco",
      "OLT",
      "Vazio",
    ]);
  });
});

describe("opções de grupo", () => {
  it("começa por Sem grupo e volta para id", () => {
    expect(groupOptions(grupos).map((o) => o.label)).toEqual([
      NO_GROUP_NAME,
      "Cisco",
      "OLT",
      "Vazio",
    ]);
    expect(groupIdOf("2")).toBe(2);
    expect(groupIdOf("")).toBeNull();
    expect(groupIdOf("1; drop")).toBeNull();
    expect(groupIdOf(undefined)).toBeNull();
  });
});

describe("copyName", () => {
  it("usa o nome do grupo e não repete", () => {
    expect(copyName("NOC", "OLT", ["NOC"])).toBe("NOC (OLT)");
    expect(copyName("NOC", "OLT", ["noc (olt)"])).toBe("NOC (OLT) 2");
    expect([...copyName("x".repeat(64), "y".repeat(64), [])].length).toBeLessThanOrEqual(64);
  });
});

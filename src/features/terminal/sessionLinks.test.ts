import { describe, expect, it } from "vitest";

import type { HostInfo } from "../../ipc/hosts";
import { buildIndex } from "./sessionLinks";

const host = (id: number, address: string, protocol: "ssh" | "telnet", folderId: number | null) =>
  ({
    id,
    address,
    port: protocol === "ssh" ? 22 : 23,
    protocol,
    credentialId: null,
    folderId,
    description: `RT-0${id}`,
    descriptionSource: "manual",
    lastUsedAt: null,
    legacyAlgorithms: false,
    previousDescription: null,
    position: null,
  }) satisfies HostInfo;

describe("IPs de sessões salvas", () => {
  it("acha pelo endereço, com a pasta; o mesmo IP em SSH e Telnet traz os dois", () => {
    const index = buildIndex(
      [
        host(1, "192.0.2.65", "ssh", 7),
        host(2, "192.0.2.65", "telnet", null),
        host(3, "192.0.2.9", "ssh", null),
      ],
      (id) => (id === 7 ? "Core" : null),
    );
    const found = index.get("192.0.2.65") ?? [];
    expect(found.map((m) => [m.host.id, m.folder])).toEqual([
      [1, "Core"],
      [2, null],
    ]);
    expect(index.get("198.51.100.1")).toBeUndefined();
  });
});

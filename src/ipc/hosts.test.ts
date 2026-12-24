import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

const hosts = await import("./hosts");

describe("hosts IPC", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
  });

  it("cada wrapper chama o comando certo com os argumentos em camelCase", async () => {
    await hosts.getSessionsTree();
    await hosts.createFolder("POP A");
    await hosts.createFolder("OLTs", 1);
    await hosts.renameFolder(1, "POP B");
    await hosts.deleteFolder(1);
    await hosts.setHostDescription(2, "RTR-01");
    await hosts.setHostDescription(2, null);
    await hosts.moveHost(2, null);
    await hosts.setHostCredential(2, 3);
    await hosts.setHostLegacyAlgorithms(2, true);
    await hosts.deleteHost(2);
    await hosts.updateCredential(3, "TACACS NOC", "noc");
    await hosts.forgetCredentialPassword(3);
    await hosts.createCredential({
      name: "Cliente Cisco",
      username: "c",
      password: null,
      enable: "e",
    });
    await hosts.setCredentialSecret(3, "enable", "e");
    await hosts.forgetCredentialEnable(3);
    await hosts.setCredentialTelnet(3, true);
    await hosts.setCredentialAfterLogin(3, "show run");
    await hosts.deleteCredential(3);
    await hosts.createCredentialGroup("OLT");
    await hosts.renameCredentialGroup(4, "OLT Huawei");
    await hosts.deleteCredentialGroup(4);
    await hosts.setCredentialGroup(3, 4);
    await hosts.setCredentialGroup(3, null);
    await hosts.duplicateCredential(3, "OLT", 4, null);
    await hosts.addShortcut(7, 2);
    await hosts.removeShortcut(7, 2);
    await hosts.addPublicRouters();
    await hosts.reorderTree(7, [
      { kind: "shortcut", id: 2 },
      { kind: "host", id: 5 },
    ]);
    await hosts.exportCredentials([3, 4], "senha-do-arquivo");
    await hosts.importCredentials(new Uint8Array([1, 2]), "senha-do-arquivo");
    await hosts.forgetHostKey("198.51.100.101", 22);
    await hosts.previewHostsImport("ip\n192.0.2.1");
    await hosts.importHosts("ip\n192.0.2.1");
    await hosts.exportHosts("senha-do-arquivo");
    await hosts.openHostsFile(new Uint8Array([1, 2]), "senha-do-arquivo");
    await hosts.resolveHostName(2, "RT-01", true);

    expect(invokeMock.mock.calls).toEqual([
      ["sessions_tree"],
      ["folder_create", { name: "POP A", parentId: null }],
      ["folder_create", { name: "OLTs", parentId: 1 }],
      ["folder_rename", { id: 1, name: "POP B" }],
      ["folder_delete", { id: 1 }],
      ["host_set_description", { id: 2, description: "RTR-01" }],
      ["host_set_description", { id: 2, description: null }],
      ["host_move", { id: 2, folderId: null }],
      ["host_set_credential", { id: 2, credentialId: 3 }],
      ["host_set_legacy_algorithms", { id: 2, enabled: true }],
      ["host_delete", { id: 2 }],
      ["credential_update", { id: 3, name: "TACACS NOC", username: "noc" }],
      ["credential_forget_password", { id: 3 }],
      [
        "credential_create",
        { request: { name: "Cliente Cisco", username: "c", password: null, enable: "e" } },
      ],
      ["credential_set_secret", { id: 3, kind: "enable", value: "e" }],
      ["credential_forget_enable", { id: 3 }],
      ["credential_set_telnet", { id: 3, enabled: true }],
      ["credential_set_after_login", { id: 3, command: "show run" }],
      ["credential_delete", { id: 3 }],
      ["credential_group_create", { name: "OLT" }],
      ["credential_group_rename", { id: 4, name: "OLT Huawei" }],
      ["credential_group_delete", { id: 4 }],
      ["credential_set_group", { id: 3, groupId: 4 }],
      ["credential_set_group", { id: 3, groupId: null }],
      ["credential_duplicate", { id: 3, name: "OLT", groupId: 4, afterLogin: null }],
      ["host_shortcut_add", { folderId: 7, hostId: 2 }],
      ["host_shortcut_remove", { folderId: 7, hostId: 2 }],
      ["public_routers_add"],
      [
        "tree_reorder",
        {
          parentId: 7,
          items: [
            { kind: "shortcut", id: 2 },
            { kind: "host", id: 5 },
          ],
        },
      ],
      ["credentials_export", { ids: [3, 4], filePassword: "senha-do-arquivo" }],
      ["credentials_import", { data: [1, 2], filePassword: "senha-do-arquivo" }],
      ["host_key_forget", { address: "198.51.100.101", port: 22 }],
      ["hosts_import_preview", { csv: "ip\n192.0.2.1" }],
      ["hosts_import", { csv: "ip\n192.0.2.1" }],
      ["hosts_export", { filePassword: "senha-do-arquivo" }],
      ["hosts_file_open", { data: [1, 2], filePassword: "senha-do-arquivo" }],
      ["host_resolve_name", { id: 2, name: "RT-01", accept: true }],
    ]);
  });

  it("propaga o erro tipado (ex.: pasta com conteúdo)", async () => {
    const erro = { kind: "conflict", message: "a pasta não está vazia" };
    invokeMock.mockRejectedValue(erro);
    await expect(hosts.deleteFolder(1)).rejects.toEqual(erro);
  });
});

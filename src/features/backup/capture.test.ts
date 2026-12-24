import { describe, expect, it } from "vitest";

import { isReadOnlyCommand } from "../telnet/autoLogin";

import {
  BackupCapture,
  isBackupCommand,
  isPrompt,
  looksComplete,
  looksRefused,
  renderLines,
  suggestCommand,
} from "./capture";

/** Alimenta a captura pedaço a pedaço e junta as respostas. */
function feed(capture: BackupCapture, chunks: string[]) {
  const replies: string[] = [];
  let done = false;
  for (const chunk of chunks) {
    const r = capture.push(chunk);
    if (r.kind === "reply") replies.push(r.text);
    if (r.kind === "done") done = true;
  }
  return { replies, done };
}

describe("suggestCommand", () => {
  it("escolhe pelo prompt e pelo fabricante", () => {
    expect(suggestCommand("[admin@RB-01] >", null)).toBe("export");
    expect(suggestCommand("<HW-01>", null)).toBe("display current-configuration");
    expect(suggestCommand("[~HW-01]", null)).toBe("display current-configuration");
    expect(suggestCommand("OLT-01#", "huawei-vrp")).toBe("display current-configuration");
    expect(suggestCommand("X460.3 #", "extreme-exos")).toBe("show configuration");
    expect(suggestCommand("RT-01#", "cisco-ios")).toBe("show running-config");
    expect(suggestCommand("RT-01#", null)).toBe("show running-config");
  });

  it("reconhece prompt", () => {
    expect(isPrompt("RT-01#")).toBe(true);
    expect(isPrompt("<HW-01>")).toBe(true);
    expect(isPrompt("Password:")).toBe(false);
    expect(isPrompt("")).toBe(false);
  });
});

describe("renderLines", () => {
  it("apaga como o terminal: backspace, CR e ESC[nD/ESC[K", () => {
    expect(
      renderLines(" --More-- \b\b\b\b\b\b\b\b\b\b          \b\b\b\b\b\b\b\b\b\binterface Gi0/1"),
    ).toEqual(["interface Gi0/1"]);
    expect(renderLines("  ---- More ----\x1b[16D                \x1b[16D vlan 10")).toEqual([
      " vlan 10",
    ]);
    expect(renderLines("abc\r\x1b[Kxy\r\nz")).toEqual(["xy", "z"]);
  });
});

describe("BackupCapture", () => {
  it("EdgeOS: responde à pausa do `less` (só um `:`)", () => {
    const c = new BackupCapture("noc@RTR-LAB-01:~$", "show configuration");
    expect(c.push("show configuration\r\ninterfaces {\r\n").kind).toBe("more");
    expect(c.push(":").kind).toBe("reply");
  });

  it("Cisco: responde ao --More-- e para no prompt", () => {
    const c = new BackupCapture("RT-01#", "show running-config");
    const { replies, done } = feed(c, [
      "show running-config\r\n",
      "Building configuration...\r\n\r\nhostname RT-01\r\n",
      " --More-- ",
      "\b\b\b\b\b\b\b\b\b\b          \b\b\b\b\b\b\b\b\b\binterface Gi0/1\r\n",
      " ip address 192.0.2.1 255.255.255.0\r\nend\r\n\r\nRT-01#",
    ]);
    expect(replies).toEqual([" "]);
    expect(done).toBe(true);
    expect(c.result()).toBe(
      "Building configuration...\r\n\r\nhostname RT-01\r\ninterface Gi0/1\r\n ip address 192.0.2.1 255.255.255.0\r\nend\r\n",
    );
  });

  it("não responde duas vezes à mesma pausa", () => {
    const c = new BackupCapture("RT-01#", "show running-config");
    expect(c.push("show running-config\r\nhostname RT-01\r\n --More-- ").kind).toBe("reply");
    // Pedaço vazio de cores, sem texto novo: a pausa antiga não conta de novo.
    expect(c.push("\x1b[0m").kind).toBe("more");
  });

  it("Huawei: ---- More ---- com ESC[nD e pergunta de parâmetro da OLT", () => {
    const c = new BackupCapture("OLT-01#", "display current-configuration");
    const { replies, done } = feed(c, [
      "display current-configuration\r\n{ <cr>|ont<K>|port<K>|section<K> }:",
      "\r\n  Command:\r\n          display current-configuration\r\n#\r\nsysname OLT-01\r\n",
      "  ---- More ( Press 'Q' to break ) ----",
      "\x1b[42D                                          \x1b[42Dvlan 100 smart\r\n#\r\nreturn\r\nOLT-01#",
    ]);
    expect(replies).toEqual(["\r", " "]);
    expect(done).toBe(true);
    const result = c.result();
    expect(result).toContain("sysname OLT-01\r\nvlan 100 smart\r\n");
    expect(result).not.toContain("More");
    expect(result).not.toContain("<cr>");
    expect(result.endsWith("return\r\n")).toBe(true);
  });

  it("MikroTik: export com cores, termina no prompt", () => {
    const c = new BackupCapture("[admin@RB-01] >", "export");
    const { done } = feed(c, [
      "export\r\n",
      "# dez/18/2026 10:00:00 by RouterOS 7.16\r\n\x1b[m\x1b[36m/interface bridge\r\n",
      "\x1b[maadd name=bridge1\r\n",
      "/ip address\r\nadd address=192.0.2.1/24 interface=bridge1\r\n[admin@RB-01] > ",
    ]);
    expect(done).toBe(true);
    const result = c.result();
    expect(result).not.toContain("\x1b");
    expect(result).toContain("add address=192.0.2.1/24 interface=bridge1\r\n");
    expect(result).not.toContain("[admin@RB-01]");
  });

  it("linha igual ao prompt no meio não encerra sem fim de linha", () => {
    const c = new BackupCapture("RT-01#", "show running-config");
    expect(c.push("show running-config\r\nbanner\r\nRT-01#").kind).toBe("done");
    // O runner espera o prompt ficar parado: chegou mais texto, continua.
    expect(c.push("\r\nmais config\r\n").kind).toBe("more");
  });

  it("para de juntar quando passa do tamanho máximo", () => {
    const c = new BackupCapture("RT-01#", "show running-config");
    expect(c.push("x".repeat(32 * 1024 * 1024 + 1)).kind).toBe("tooBig");
  });
});

describe("looksRefused", () => {
  it("erro do equipamento ou quase nada", () => {
    expect(looksRefused("% Invalid input detected at '^' marker.\r\n")).toBe(true);
    expect(looksRefused("")).toBe(true);
    expect(looksRefused("hostname RT-01\r\ninterface Gi0/1\r\nend\r\n")).toBe(false);
  });
});

describe("isBackupCommand", () => {
  const readOnly = isReadOnlyCommand;
  it("aceita só comandos que mostram algo", () => {
    expect(isBackupCommand("show running-config", readOnly)).toBe(true);
    expect(isBackupCommand("display current-configuration", readOnly)).toBe(true);
    expect(isBackupCommand("export", readOnly)).toBe(true);
    expect(isBackupCommand("export file=x", readOnly)).toBe(false);
    expect(isBackupCommand("terminal length 0", readOnly)).toBe(false);
    expect(isBackupCommand("reload", readOnly)).toBe(false);
    expect(isBackupCommand("show run; reload", readOnly)).toBe(false);
    expect(isBackupCommand("", readOnly)).toBe(false);
  });
});

describe("saída hostil do equipamento", () => {
  it("cursor gigante não aloca memória", () => {
    const lines = renderLines("a\x1b[2147483647Cb\x1b[999999999Gc");
    expect(lines[0]?.length ?? 0).toBeLessThanOrEqual(4096);
  });

  it("linha enorme de traços não trava a captura", () => {
    const c = new BackupCapture("RT-01#", "show running-config");
    c.push("show running-config\r\n");
    const started = performance.now();
    for (let i = 0; i < 200; i++) c.push("-".repeat(1000));
    expect(performance.now() - started).toBeLessThan(1000);
  });

  it("Enter na pergunta de parâmetro só uma vez, logo no começo", () => {
    const c = new BackupCapture("OLT-01#", "display current-configuration");
    expect(c.push("display current-configuration\r\n{ <cr>|ont<K> }:").kind).toBe("reply");
    expect(c.push("\r\nsysname OLT-01\r\n{ <cr>|x }:").kind).toBe("more");
  });
});

describe("looksComplete", () => {
  it("confere o fim de cada fabricante", () => {
    expect(looksComplete("show running-config", "hostname RT-01\r\nend\r\n")).toBe(true);
    expect(looksComplete("sh run", "hostname RT-01\r\ninterface Gi0/1\r\n")).toBe(false);
    expect(looksComplete("display current-configuration", "#\r\nreturn\r\n")).toBe(true);
    expect(looksComplete("export", "/ip address\r\n")).toBe(true);
  });
});

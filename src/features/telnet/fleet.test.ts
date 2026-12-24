import { describe, expect, it } from "vitest";
import { BACKUP_COMMANDS, BackupCapture, isBackupCommand, suggestCommand } from "../backup/capture";
import { isReadOnlyCommand, shellPrompt } from "./autoLogin";
import { promptKind } from "./loginFill";

/**
 * Prompt, pedido de login e pausa de página de cada fabricante, para um equipamento novo não pegar
 * ninguém de surpresa. Formatos conferidos nos modelos do Oxidized (`lib/oxidized/model/*.rb`);
 * nomes fictícios. Fabricante novo: some uma linha aqui.
 */
describe("prompt depois do login", () => {
  it.each([
    ["Cisco IOS, Datacom, ZTE, Raisecom, VSOL", "SW-LAB-01#", "#"],
    ["Cisco IOS sem enable", "SW-LAB-01>", ">"],
    ["Cisco IOS-XR", "RP/0/RSP0/CPU0:RTR-LAB-01#", "#"],
    ["Huawei VRP, H3C", "<RTR-LAB-01>", ">"],
    ["MikroTik", "[noc@RTR LAB 01] >", "#"],
    ["Juniper", "noc@RTR-LAB-01>", ">"],
    ["Extreme EXOS", "* SW-LAB-01.1 #", "#"],
    ["Ubiquiti EdgeOS, VyOS", "noc@RTR-LAB-01:~$", "#"],
    ["Ubiquiti EdgeSwitch", "(SW-LAB-01) >", ">"],
    ["Fortinet", "FW-LAB-01 #", "#"],
    ["Fortinet, usuário só de leitura", "FW-LAB-01 $", "#"],
    ["Nokia SR OS", "A:RTR-LAB-01#", "#"],
    ["Nokia SR OS, config não salva", "*A:RTR-LAB-01#", "#"],
    ["Ciena", "SW-LAB-01*>", ">"],
    ["Palo Alto", "noc@FW-LAB-01(active)>", ">"],
  ] as const)("%s", (_, linha, esperado) => {
    expect(shellPrompt(`${linha} `)).toBe(esperado);
  });

  it.each(["##########", "# Acesso restrito #", "********", "custa 10$", "[OK]"])(
    "moldura de aviso não é prompt: %s",
    (linha) => {
      expect(shellPrompt(linha)).toBeNull();
    },
  );
});

describe("pedido de login", () => {
  it.each([
    ["Username:", "username"],
    ["login:", "username"],
    ["RTR-LAB-01 login:", "username"],
    ["User:", "username"],
    ["User Name:", "username"],
    [">>User name:", "username"],
    ["Please Enter Login Name:", "username"],
    ["Password:", "password"],
    ["password :", "password"],
    ["Please Enter Password:", "password"],
    [">>User password:", "password"],
  ] as const)("%s", (linha, esperado) => {
    expect(promptKind(linha)).toBe(esperado);
  });
});

describe("pausa de página", () => {
  it.each([
    ["Cisco, Datacom, ZTE, Fortinet", "--More-- "],
    ["Huawei, H3C", "  ---- More ----"],
    ["Cisco ASA", "<--- More --->"],
    ["Juniper", "---(more 45%)---"],
    ["Extreme EXOS", "Press <SPACE> to continue or <Q> to quit:"],
    ["HP/Aruba", "-- MORE --, next page: Space, next line: Enter, quit: Control-C"],
    ["MikroTik", "-- [Q quit|D dump|down]"],
    ["EdgeOS, VyOS", ":"],
    ["Nokia SR OS, TP-Link", "Press any key to continue (Q to quit)"],
    ["Fiberhome", "--Press any key to continue Ctrl+c to stop--"],
  ])("%s", (_, pausa) => {
    const c = new BackupCapture("RTR-LAB-01#", "show");
    c.push("show\r\nlinha 1\r\n");
    expect(c.push(pausa).kind).toBe("reply");
  });
});

describe("comando de backup sugerido pelo prompt", () => {
  it("todo comando oferecido é aceito; outro `admin` não", () => {
    for (const { command } of BACKUP_COMMANDS)
      expect(isBackupCommand(command, isReadOnlyCommand)).toBe(true);
    for (const command of ["admin reboot now", "admin save", "admin display-config x", "admin"])
      expect(isBackupCommand(command, isReadOnlyCommand)).toBe(false);
  });

  it.each([
    ["noc@RTR-LAB-01:~$", "show configuration"],
    ["noc@RTR-LAB-01>", "show configuration"],
    ["FW-LAB-01 #", "show"],
    ["FW-LAB-01 $", "show"],
    ["A:RTR-LAB-01#", "admin display-config"],
    ["*A:RTR-LAB-01#", "admin display-config"],
    ["SW-LAB-01#", "show running-config"],
    ["RP/0/RSP0/CPU0:RTR-LAB-01#", "show running-config"],
    ["(SW-LAB-01) #", "show running-config"],
  ])("%s", (prompt, comando) => {
    expect(suggestCommand(prompt, null)).toBe(comando);
  });
});

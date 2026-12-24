import { describe, expect, it } from "vitest";

import type { LoginField } from "../../ipc/telnet";
import { fillEnable, fillLogin, type FillIo, PROMPT_WAIT_MS, promptKind } from "./loginFill";

/** Equipamento falso: cada envio troca a linha do cursor pelo que ele responderia. */
function equipamento(inicial: string, respostas: Record<string, string> = {}) {
  let linha = inicial;
  let fechado = false;
  const enviados: string[] = [];
  let esperado = 0;
  const io: FillIo = {
    readLine: () => Promise.resolve(linha),
    send: (field: LoginField) => {
      enviados.push(field);
      linha = respostas[field] ?? linha;
      return Promise.resolve();
    },
    sendText: (text) => {
      enviados.push(text);
      linha = respostas[text] ?? linha;
      return Promise.resolve();
    },
    sleep: (ms) => {
      esperado += ms;
      return Promise.resolve();
    },
    cancelled: () => fechado,
  };
  return { io, enviados, esperado: () => esperado, fechar: () => (fechado = true) };
}

describe("promptKind", () => {
  it("reconhece os pedidos de login dos fabricantes", () => {
    for (const linha of [
      "Username: ",
      "User name:",
      "login:",
      "Login: ",
      "router login:",
      "Usuário:",
      "Username(1-32 chars):",
      ">>User name:",
      ">> User name: ",
    ]) {
      expect(promptKind(linha), linha).toBe("username");
    }
    for (const linha of [
      "Password: ",
      "password:",
      "Senha:",
      "Enter secret:",
      "Password(1-16):",
      ">>User password:",
    ]) {
      expect(promptKind(linha), linha).toBe("password");
    }
    for (const linha of [
      "SW-01#",
      "Router>",
      "Last login: Tue Dec 1",
      "Password: incorrect",
      "R1(config)#username x password:",
      "SW-01#show users login:",
      "New password:",
      "Enter new password:",
      "Confirm password:",
      "Retype password:",
      "Nova senha:",
      "OLT-01>>User name:",
      ">>>User name:",
      "",
    ]) {
      expect(promptKind(linha), linha).toBeNull();
    }
  });
});

describe("fillLogin", () => {
  it("usuário e, quando o equipamento pede, a senha", async () => {
    const e = equipamento("Username: ", { username: "Password: ", password: "SW-01>" });
    expect(await fillLogin(e.io, true)).toBe("done");
    expect(e.enviados).toEqual(["username", "password"]);
  });

  it("equipamento que só pede a senha", async () => {
    const e = equipamento("Password: ");
    expect(await fillLogin(e.io, true)).toBe("done");
    expect(e.enviados).toEqual(["password"]);
  });

  it("nunca manda a senha sem o equipamento pedir", async () => {
    const semPedido = equipamento("SW-01#");
    expect(await fillLogin(semPedido.io, true)).toBe("noPrompt");
    expect(semPedido.enviados).toEqual([]);

    const naoPediu = equipamento("Username: ", { username: "% Login invalid" });
    expect(await fillLogin(naoPediu.io, true)).toBe("noPasswordPrompt");
    expect(naoPediu.enviados).toEqual(["username"]);
    expect(naoPediu.esperado()).toBeGreaterThanOrEqual(PROMPT_WAIT_MS);
  });

  it("sem senha salva: manda só o usuário, ou avisa", async () => {
    const e = equipamento("login:", { username: "Password:" });
    expect(await fillLogin(e.io, false)).toBe("done");
    expect(e.enviados).toEqual(["username"]);
    expect(await fillLogin(equipamento("Password:").io, false)).toBe("noPassword");
  });

  it("aba fechada no meio: para", async () => {
    const e = equipamento("Username: ");
    e.fechar();
    expect(await fillLogin(e.io, true)).toBe("cancelled");
    expect(e.enviados).toEqual(["username"]);
  });
});

describe("fillEnable", () => {
  it("do prompt com >: digita enable e a senha quando pedida", async () => {
    const e = equipamento("SW-01>", { "enable\r": "Password: ", enable: "SW-01#" });
    expect(await fillEnable(e.io)).toBe("done");
    expect(e.enviados).toEqual(["enable\r", "enable"]);
  });

  it("já pedindo a senha, já no # ou sem prompt", async () => {
    const pedindo = equipamento("Password:");
    expect(await fillEnable(pedindo.io)).toBe("done");
    expect(pedindo.enviados).toEqual(["enable"]);
    expect(await fillEnable(equipamento("SW-01#").io)).toBe("alreadyEnabled");
    expect(await fillEnable(equipamento("Username:").io)).toBe("noPrompt");
  });

  it("enable sem pedido de senha: não manda a senha", async () => {
    const e = equipamento("SW-01>", { "enable\r": "SW-01#" });
    expect(await fillEnable(e.io)).toBe("noPasswordPrompt");
    expect(e.enviados).toEqual(["enable\r"]);
  });
});

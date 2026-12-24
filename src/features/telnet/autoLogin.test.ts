import { describe, expect, it } from "vitest";

import type { LoginField } from "../../ipc/telnet";
import {
  autoLogin,
  autoMessage,
  isReadOnlyCommand,
  rememberAfter,
  LOGIN_WAIT_MS,
  shellPrompt,
  waitForLoginPrompt,
  type AutoCredential,
} from "./autoLogin";
import type { FillIo } from "./loginFill";

/**
 * Equipamento falso. Cada envio troca a fila de linhas que o cursor mostra: cada leitura tira uma
 * e a última fica (como a tela parada no prompt).
 */
function equipamento(inicial: string[], respostas: Record<string, string[]> = {}) {
  let fila = [...inicial];
  let fechado = false;
  const enviados: string[] = [];
  const reagir = (o: string) => {
    enviados.push(o);
    const proxima = respostas[o];
    if (proxima) fila = [...proxima];
    return Promise.resolve();
  };
  const io: FillIo = {
    readLine: () => Promise.resolve(fila.length > 1 ? (fila.shift() as string) : (fila[0] ?? "")),
    send: (field: LoginField) => reagir(field),
    sendText: (text) => reagir(text),
    sleep: () => Promise.resolve(),
    cancelled: () => fechado,
  };
  return { io, enviados, fechar: () => (fechado = true) };
}

const cisco: AutoCredential = { hasPassword: true, hasEnable: true, afterLogin: "show run" };

describe("shellPrompt", () => {
  it("reconhece o prompt de comando e ignora pedido de login", () => {
    expect(shellPrompt("SW-01#")).toBe("#");
    expect(shellPrompt("Router> ")).toBe(">");
    expect(shellPrompt("<HUAWEI>")).toBe(">");
    expect(shellPrompt("Password:")).toBeNull();
    expect(shellPrompt("")).toBeNull();
    expect(shellPrompt("% Login invalid")).toBeNull();
  });

  it("MikroTik vale como prompt final (não tem enable)", () => {
    expect(shellPrompt("[admin@RB-01] > ")).toBe("#");
    expect(shellPrompt("[admin@RB-01] /ip/address> ")).toBe("#");
    expect(shellPrompt("[suporte@CCR BORDA] >")).toBe("#");
    expect(shellPrompt("[admin@RB-01] >> texto")).toBeNull();
  });

  it("EdgeOS e VyOS (prompt de Linux) valem como prompt final", () => {
    expect(shellPrompt("noc@RTR-LAB-01:~$ ")).toBe("#");
    expect(shellPrompt("noc@RTR-LAB-01:/config$")).toBe("#");
    expect(shellPrompt("noc@RTR-LAB-01# ")).toBe("#");
    expect(shellPrompt("custa 10$")).toBeNull();
  });
});

describe("waitForLoginPrompt", () => {
  it("acha o pedido de login, o prompt sem login, ou desiste", async () => {
    expect(await waitForLoginPrompt(equipamento(["", "Trying...", "Username: "]).io)).toBe(
      "loginPrompt",
    );
    expect(await waitForLoginPrompt(equipamento(["SW-01#"]).io)).toBe("shell");
    expect(await waitForLoginPrompt(equipamento(["banner"]).io, LOGIN_WAIT_MS)).toBe("timeout");
    const fechado = equipamento([""]);
    fechado.fechar();
    expect(await waitForLoginPrompt(fechado.io)).toBe("cancelled");
  });
});

describe("autoLogin", () => {
  it("MikroTik: Login/Password e pronto, sem digitar enable mesmo com senha de enable salva", async () => {
    const eq = equipamento(["Login: "], {
      username: ["Password: "],
      password: ["", "  MMM      MMM       KKK", "[admin@RB-01] > "],
    });
    expect(await autoLogin(eq.io, { ...cisco, afterLogin: "export" })).toBe("done");
    expect(eq.enviados).toEqual(["username", "password", "export\r"]);
  });

  it("MikroTik: cursor volta um instante ao Password: (teste do terminal) e não é recusa", async () => {
    const eq = equipamento(["Login: "], {
      username: ["Password: "],
      password: ["", "", "Password: ", "Password: ", "", "  MMM      MMM", "[admin@CCR-01] > "],
    });
    expect(await autoLogin(eq.io, { ...cisco, afterLogin: "export" })).toBe("done");
    expect(eq.enviados).toEqual(["username", "password", "export\r"]);
  });

  it("num Linux como root também não digita `sh`", async () => {
    for (const prompt of ["root@LAB-SSH-01:~# ", "[root@LAB-SSH-01 ~]# ", "# "]) {
      const linux = equipamento(["Password: "], { password: ["", prompt] });
      const cred = { ...cisco, hasEnable: false, afterLogin: "sh run" };
      expect(await autoLogin(linux.io, cred), prompt).toBe("done");
      expect(linux.enviados, prompt).toEqual(["password"]);
    }
  });

  it("aviso de entrada lido pela metade não passa por prompt", async () => {
    const sw = equipamento(["Password: "], {
      password: ["", "#", "######", "Aviso $", "Aviso $ 10", "", "FW-LAB-01 $ "],
    });
    const cred = { ...cisco, hasEnable: false, afterLogin: "show" };
    expect(await autoLogin(sw.io, cred)).toBe("done");
    expect(sw.enviados).toEqual(["password", "show\r"]);
  });

  it("EdgeOS: entra e roda o comando salvo; nunca digita enable nem `sh`", async () => {
    const login = () =>
      equipamento(["RTR-LAB-01 login: "], {
        username: ["Password: "],
        password: ["", "Welcome to EdgeOS", "noc@RTR-LAB-01:~$ "],
      });
    const eq = login();
    expect(await autoLogin(eq.io, { ...cisco, afterLogin: "show configuration" })).toBe("done");
    expect(eq.enviados).toEqual(["username", "password", "show configuration\r"]);
    // Num Linux, `sh run` executaria o arquivo `run`.
    const linux = login();
    expect(await autoLogin(linux.io, { ...cisco, afterLogin: "sh run" })).toBe("done");
    expect(linux.enviados).toEqual(["username", "password"]);
  });

  it("Cisco: usuário, senha, enable e show run, nessa ordem", async () => {
    const eq = equipamento(["Username: "], {
      username: ["Password: "],
      password: ["", "RT-CLIENTE>"],
      "enable\r": ["Password: "],
      enable: ["", "RT-CLIENTE#"],
    });
    expect(await autoLogin(eq.io, cisco)).toBe("done");
    expect(eq.enviados).toEqual(["username", "password", "enable\r", "enable", "show run\r"]);
  });

  it("login recusado: para na primeira tentativa, sem enable nem comando", async () => {
    const eq = equipamento(["Username: "], {
      username: ["Password: "],
      password: ["", "% Login invalid", "", "Username: "],
    });
    expect(await autoLogin(eq.io, cisco)).toBe("refused");
    expect(eq.enviados).toEqual(["username", "password"]);
  });

  it("mesma senha pedida na mesma linha: não insiste e não chama de recusa (pode ser AAA lento)", async () => {
    const eq = equipamento(["Password: "], { password: ["Password: "] });
    expect(await autoLogin(eq.io, cisco)).toBe("timeout");
    expect(eq.enviados).toEqual(["password"]);
  });

  it("enable recusado: não manda o comando", async () => {
    const eq = equipamento(["Username: "], {
      username: ["Password: "],
      password: ["", "RT>"],
      "enable\r": ["Password: "],
      enable: ["", "% Access denied", "RT>"],
    });
    expect(await autoLogin(eq.io, cisco)).toBe("enableRefused");
    expect(eq.enviados).not.toContain("show run\r");
  });

  it("sem enable salvo: o comando vai no prompt >", async () => {
    const eq = equipamento(["login: "], {
      username: ["Password: "],
      password: ["", "OLT>"],
    });
    const raisecom = { hasPassword: true, hasEnable: false, afterLogin: "show version" };
    expect(await autoLogin(eq.io, raisecom)).toBe("done");
    expect(eq.enviados).toEqual(["username", "password", "show version\r"]);
  });

  it("já cai no #: não digita enable", async () => {
    const eq = equipamento(["Username: "], {
      username: ["Password: "],
      password: ["", "DM4100#"],
    });
    expect(await autoLogin(eq.io, cisco)).toBe("done");
    expect(eq.enviados).toEqual(["username", "password", "show run\r"]);
  });

  it("sem senha salva: só o usuário, o resto é com quem está na tela", async () => {
    const eq = equipamento(["Username: "], { username: ["Password: "] });
    expect(await autoLogin(eq.io, { ...cisco, hasPassword: false })).toBe("done");
    expect(eq.enviados).toEqual(["username"]);
    const so_senha = equipamento(["Password: "]);
    expect(await autoLogin(so_senha.io, { ...cisco, hasPassword: false })).toBe("noPassword");
    expect(so_senha.enviados).toEqual([]);
  });

  it("cancelado no meio (usuário digitou): para antes da senha", async () => {
    let digitou = false;
    const eq = equipamento(["Username: "], { username: ["Password: "] });
    const io: FillIo = {
      ...eq.io,
      send: async (field) => {
        await eq.io.send(field);
        digitou = true;
      },
      cancelled: () => digitou,
    };
    expect(await autoLogin(io, cisco)).toBe("cancelled");
    expect(eq.enviados).toEqual(["username"]);
  });

  it("comando com Enter no meio nunca é digitado", async () => {
    const eq = equipamento(["Username: "], {
      username: ["Password: "],
      password: ["", "RT#"],
    });
    expect(await autoLogin(eq.io, { ...cisco, afterLogin: "show run\rreload" })).toBe("done");
    expect(eq.enviados).toEqual(["username", "password"]);
  });

  it("comando de depois passa as páginas quando dá (runCommand)", async () => {
    const eq = equipamento(["Username: "], {
      username: ["Password: "],
      password: ["", "RT#"],
    });
    const rodados: string[] = [];
    const io: FillIo = {
      ...eq.io,
      runCommand: (command) => {
        rodados.push(command);
        return Promise.reject(new Error("parou no meio"));
      },
    };
    // Falha ao passar as páginas não estraga o login.
    expect(await autoLogin(io, cisco)).toBe("done");
    expect(rodados).toEqual(["show run"]);
    expect(eq.enviados).toEqual(["username", "password"]);
  });

  it("comando que não é de leitura nunca é digitado", async () => {
    const eq = equipamento(["Username: "], {
      username: ["Password: "],
      password: ["", "RT#"],
    });
    expect(await autoLogin(eq.io, { ...cisco, afterLogin: "reload" })).toBe("done");
    expect(eq.enviados).toEqual(["username", "password"]);
    expect(isReadOnlyCommand("sh run | i host")).toBe(true);
    expect(isReadOnlyCommand("terminal length 0")).toBe(true);
    expect(isReadOnlyCommand("show run; reload")).toBe(false);
    expect(isReadOnlyCommand("conf t")).toBe(false);
    expect(isReadOnlyCommand("export")).toBe(true);
    expect(isReadOnlyCommand("/export terse")).toBe(true);
    expect(isReadOnlyCommand("export file=backup")).toBe(false);
    expect(isReadOnlyCommand("/export show-sensitive")).toBe(false);
  });

  it("só leitura de verdade: sem gravar no equipamento nem shell", () => {
    for (const ok of [
      "show running-config",
      "sh run | i hostname",
      "show run | section interface",
      "display current-configuration | include sysname",
      "dis cur | no-more",
      "show interface gi0/1",
      "show ip route | count",
    ]) {
      expect(isReadOnlyCommand(ok), ok).toBe(true);
    }
    for (const bad of [
      "show running-config | redirect flash:x",
      "show run | tee flash:x",
      "show run | append flash:x",
      "show run > bootflash:x",
      "sh -c 'rm -rf ~'",
      "sh script.sh",
      "sh /tmp/x",
      "show $(reboot)",
      "show `id`",
      "show run | ",
      "show run & reload",
    ]) {
      expect(isReadOnlyCommand(bad), bad).toBe(false);
    }
  });

  it("tela sem pedido de login: não digita nada", async () => {
    const eq = equipamento(["RT#"]);
    expect(await autoLogin(eq.io, cisco)).toBe("noPrompt");
    expect(eq.enviados).toEqual([]);
  });

  it("mensagens só para o que o usuário precisa resolver", () => {
    expect(autoMessage("done")).toBeNull();
    expect(autoMessage("refused")).toBeNull();
    expect(autoMessage("enableRefused")).toMatch(/enable/);
  });
});

describe("rememberAfter", () => {
  it("login escolhido só fica lembrado se o equipamento aceitou", () => {
    expect(rememberAfter("done", "chosen")).toBe("remember");
    for (const result of ["refused", "timeout", "cancelled", "noPrompt", null] as const) {
      expect(rememberAfter(result, "chosen")).toBe("keep");
    }
  });

  it("login lembrado recusado é esquecido (não digita a senha errada de novo)", () => {
    expect(rememberAfter("refused", "remembered")).toBe("forget");
    // Senha pedida de novo na mesma linha vira timeout: também não digita de novo.
    expect(rememberAfter("timeout", "remembered")).toBe("forget");
    for (const result of ["done", "cancelled", "enableRefused", null] as const) {
      expect(rememberAfter(result, "remembered")).toBe("keep");
    }
  });
});

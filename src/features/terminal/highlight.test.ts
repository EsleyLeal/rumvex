import { describe, expect, it } from "vitest";
import { Highlighter, highlightText, MAX_HIGHLIGHT_CHARS } from "./highlight";
import { detectVendor, profile } from "./highlight/profiles";

const ESC = "\x1b";
const RED = 31;
const GREEN = 32;
const BLUE = 34;
const MAGENTA = 35;
const BRIGHT_CYAN = 96;
const CYAN = 36;
const BRIGHT_GREEN = 92;
const BRIGHT_YELLOW = 93;
const cor = (code: number, texto: string) => `${ESC}[${code}m${texto}${ESC}[39m`;
// eslint-disable-next-line no-control-regex -- tirar as cores é o objetivo
const semCor = (texto: string) => texto.replace(/\x1b\[\d*m/g, "");

const ios = profile("cisco-ios");
const xr = profile("cisco-iosxr");
const exos = profile("extreme-exos");
const vrp = profile("huawei-vrp");
const edge = profile("edgeos");

describe("regras globais", () => {
  it("erro de comando: a linha da mensagem em vermelho", () => {
    expect(highlightText("% Invalid input detected at '^' marker.")).toBe(
      cor(RED, "% Invalid input detected at '^' marker."),
    );
    expect(highlightText("%% Invalid input detected at '^' marker.")).toBe(
      cor(RED, "%% Invalid input detected at '^' marker."),
    );
    expect(highlightText("% Incomplete command.")).toBe(cor(RED, "% Incomplete command."));
  });

  it("interfaces e endereços em magenta; máscara na cor padrão", () => {
    expect(highlightText("GigabitEthernet0/0.3451 Gi0/0.3451 BE2.107 Ethernet1/1 ge-0/0/0")).toBe(
      [
        cor(MAGENTA, "GigabitEthernet0/0.3451"),
        cor(MAGENTA, "Gi0/0.3451"),
        cor(MAGENTA, "BE2.107"),
        cor(MAGENTA, "Ethernet1/1"),
        cor(MAGENTA, "ge-0/0/0"),
      ].join(" "),
    );
    expect(highlightText("192.0.2.1 255.255.255.252 2001:db8::1/64 198.51.100.0/24")).toBe(
      `${cor(MAGENTA, "192.0.2.1")} 255.255.255.252 ${cor(MAGENTA, "2001:db8::1/64")} ${cor(MAGENTA, "198.51.100.0/24")}`,
    );
    expect(highlightText("mac 0011.2233.4455")).toBe(`mac ${cor(MAGENTA, "0011.2233.4455")}`);
  });

  it("estados: bom verde, ruim vermelho, desligado pelo admin amarelo", () => {
    expect(highlightText("up down admin-down administratively down")).toBe(
      [
        cor(BRIGHT_GREEN, "up"),
        cor(RED, "down"),
        cor(BRIGHT_YELLOW, "admin-down"),
        cor(BRIGHT_YELLOW, "administratively down"),
      ].join(" "),
    );
    expect(highlightText(" shutdown")).toBe(` ${cor(BRIGHT_YELLOW, "shutdown")}`);
    expect(highlightText(" no shutdown")).toBe(` ${cor(BRIGHT_GREEN, "no shutdown")}`);
  });

  it("BGP: Active/Idle na tabela de vizinhos é sessão caída; fora dela, Active é bom", () => {
    expect(
      highlightText(
        "192.0.2.9       4        65000       0       0        0    0    0 never    Active",
      ),
    ).toContain(cor(RED, "Active"));
    expect(highlightText("  State is Active")).toContain(cor(BRIGHT_GREEN, "Active"));
  });

  it("ping: !!!!! verde, com perda vermelho, taxa de sucesso", () => {
    expect(highlightText("!!!!!")).toBe(cor(BRIGHT_GREEN, "!!!!!"));
    expect(highlightText("!!.!!")).toBe(cor(RED, "!!.!!"));
    expect(highlightText("Success rate is 100 percent (5/5)")).toContain(
      cor(BRIGHT_GREEN, "Success rate is 100 percent"),
    );
    expect(highlightText("Success rate is 0 percent (0/5)")).toContain(
      cor(RED, "Success rate is 0 percent"),
    );
  });

  it("comentário, cabeçalho e mensagem informativa", () => {
    expect(highlightText("! Last configuration change")).toBe(
      cor(GREEN, "! Last configuration change"),
    );
    expect(highlightText("Building configuration...")).toBe(cor(CYAN, "Building configuration..."));
    expect(
      highlightText("Interface                      Status         Protocol Description"),
    ).toBe(cor(CYAN, "Interface                      Status         Protocol Description"));
  });

  it("pedido de login não é palavra-chave de configuração", () => {
    expect(highlightText("Username: ")).toBe("Username: ");
    expect(highlightText("username admin privilege 15")).toBe(
      `${cor(BLUE, "username")} admin privilege 15`,
    );
  });

  it("contador com erro só quando não é zero; palavra dentro de outra não pinta", () => {
    expect(highlightText("15 input errors, 0 CRC")).toBe(
      `${cor(BRIGHT_YELLOW, "15 input errors")}, 0 CRC`,
    );
    expect(highlightText("setup download uptime")).toBe("setup download uptime");
  });

  it("texto enorme passa sem destaque", () => {
    const grande = "up ".repeat(MAX_HIGHLIGHT_CHARS);
    expect(highlightText(grande)).toBe(grande);
  });
});

describe("Cisco IOS (amostras com dados fictícios)", () => {
  it("configuração de interface", () => {
    const linhas = [
      "interface GigabitEthernet0/0.3451",
      " description CIRCUITO-A",
      " encapsulation dot1Q 3451",
      " ip address 192.0.2.222 255.255.255.252",
    ];
    expect(linhas.map((l) => highlightText(l, ios))).toEqual([
      `${cor(BLUE, "interface")} ${cor(MAGENTA, "GigabitEthernet0/0.3451")}`,
      ` ${cor(BLUE, "description")} CIRCUITO-A`,
      ` ${cor(BLUE, "encapsulation")} dot1Q 3451`,
      ` ${cor(BLUE, "ip address")} ${cor(MAGENTA, "192.0.2.222")} 255.255.255.252`,
    ]);
  });

  it("show interfaces description e ping", () => {
    expect(highlightText("Gi0/0   up   up   UPLINK", ios)).toBe(
      `${cor(MAGENTA, "Gi0/0")}   ${cor(BRIGHT_GREEN, "up")}   ${cor(BRIGHT_GREEN, "up")}   UPLINK`,
    );
    expect(
      highlightText(
        "Success rate is 100 percent (250/250), round-trip min/avg/max = 44/46/48 ms",
        ios,
      ),
    ).toBe(
      `${cor(BRIGHT_GREEN, "Success rate is 100 percent")} (250/250), round-trip min/avg/max = 44/46/48 ms`,
    );
  });
});

describe("Cisco IOS XR", () => {
  it("show interfaces description", () => {
    expect(highlightText("BE2.3   up   down", xr)).toBe(
      `${cor(MAGENTA, "BE2.3")}   ${cor(BRIGHT_GREEN, "up")}   ${cor(RED, "down")}`,
    );
    expect(highlightText("BE2.11  admin-down  admin-down  RT-CLIENTE-01", xr)).toBe(
      `${cor(MAGENTA, "BE2.11")}  ${cor(BRIGHT_YELLOW, "admin-down")}  ${cor(BRIGHT_YELLOW, "admin-down")}  RT-CLIENTE-01`,
    );
  });
});

describe("Extreme EXOS", () => {
  it("legenda e tabela de portas", () => {
    expect(highlightText("Port State: D-Disabled, E-Enabled", exos)).toBe(
      cor(CYAN, "Port State: D-Disabled, E-Enabled"),
    );
    expect(
      highlightText("Link State: A-Active, R-Ready, NP-Port not present, L-Loopback", exos),
    ).toBe(cor(CYAN, "Link State: A-Active, R-Ready, NP-Port not present, L-Loopback"));
    expect(highlightText("1                      Default    E      A      1000 FULL", exos)).toBe(
      `1                      Default    ${cor(BRIGHT_GREEN, "E")}      ${cor(BRIGHT_GREEN, "A")}      1000 ${cor(BRIGHT_GREEN, "FULL")}`,
    );
    expect(highlightText("2                      Default    D      R", exos)).toBe(
      `2                      Default    ${cor(BRIGHT_YELLOW, "D")}      ${cor(RED, "R")}`,
    );
    expect(highlightText("% Invalid input detected at '^' marker.", exos)).toBe(
      cor(RED, "% Invalid input detected at '^' marker."),
    );
  });
});

describe("Huawei VRP", () => {
  it("display interface brief", () => {
    expect(
      highlightText("GE0/0/1                       up    up        0.01%  0.01%", vrp),
    ).toContain(cor(MAGENTA, "GE0/0/1"));
    expect(highlightText("GE0/0/2                       *down down", vrp)).toBe(
      `${cor(MAGENTA, "GE0/0/2")}                       ${cor(BRIGHT_YELLOW, "*down")} ${cor(RED, "down")}`,
    );
    expect(highlightText("*down: administratively down", vrp)).toBe(
      cor(CYAN, "*down: administratively down"),
    );
    expect(highlightText(" undo shutdown", vrp)).toBe(` ${cor(BRIGHT_GREEN, "undo shutdown")}`);
  });
});

describe("Ubiquiti EdgeOS (dados fictícios)", () => {
  const CONFIG = [
    "interfaces {",
    "    ethernet eth0 {",
    "        address 192.0.2.1/24",
    "        duplex auto",
    "        vif 100 {",
    "        }",
    "    }",
    "}",
  ];
  const PROMPT = "noc@RTR-LAB-01:~$ ";

  it("blocos, opções, interfaces e estados", () => {
    expect(CONFIG.map((l) => highlightText(l, edge)).slice(0, 5)).toEqual([
      `${cor(BLUE, "interfaces")} {`,
      `    ${cor(BLUE, "ethernet")} ${cor(MAGENTA, "eth0")} {`,
      `        ${cor(CYAN, "address")} ${cor(MAGENTA, "192.0.2.1/24")}`,
      `        ${cor(CYAN, "duplex")} auto`,
      `        ${cor(BLUE, "vif")} 100 {`,
    ]);
    expect(highlightText("        hwnat disable", edge)).toBe(
      `        ${cor(CYAN, "hwnat")} ${cor(BRIGHT_YELLOW, "disable")}`,
    );
    expect(highlightText("        disable", edge)).toBe(`        ${cor(BRIGHT_YELLOW, "disable")}`);
    expect(highlightText("eth1         -                 u/D  ", edge)).toContain(cor(RED, "u/D"));
    expect(highlightText("set interfaces ethernet eth0 duplex auto", edge)).toContain(
      `${cor(BLUE, "set")} interfaces ethernet ${cor(MAGENTA, "eth0")}`,
    );
  });

  it("é reconhecido pela configuração, e o texto não muda", () => {
    const h = new Highlighter();
    const entrada = `${PROMPT}show configuration \r\n${CONFIG.join("\r\n")}\r\n${PROMPT}`;
    const saida = h.push(entrada) + h.flush();
    expect(h.profileId).toBe("edgeos");
    expect(saida).toContain(`${cor(BLUE, "ethernet")} ${cor(MAGENTA, "eth0")}`);
    expect(semCor(saida)).toBe(entrada);
  });

  it("pinta a configuração mesmo se o shell mandou cor antes", () => {
    const h = new Highlighter();
    h.push(`${ESC}[01;34mpasta${ESC}[0m\r\n${PROMPT}`);
    expect(h.passthrough).toBe(true);
    expect(h.push(`${CONFIG.join("\r\n")}\r\n`)).toContain(cor(BLUE, "interfaces"));
    expect(h.passthrough).toBe(false);
  });

  it("Linux comum continua como veio", () => {
    const h = new Highlighter();
    h.push(`${PROMPT}cat nginx.conf\r\nhttp {\r\n    server {\r\n    }\r\n}\r\n${PROMPT}`);
    h.flush();
    expect(h.profileId).toBe("global");
  });
});

describe("detecção do fabricante pelo prompt", () => {
  it("cada prompt no seu fabricante", () => {
    expect(detectVendor("RT-01#")).toBe("cisco-ios");
    expect(detectVendor("RT-01(config-if)#")).toBe("cisco-ios");
    expect(detectVendor("SW-ACESSO>")).toBe("cisco-ios");
    expect(detectVendor("RP/0/RSP0/CPU0:RT-BORDA#")).toBe("cisco-iosxr");
    expect(detectVendor("* SW-CORE.12 # ")).toBe("extreme-exos");
    expect(detectVendor("SW-CORE.3 #")).toBe("extreme-exos");
    expect(detectVendor("* Slot-1 Stack.3 # ")).toBe("extreme-exos");
    expect(detectVendor("Slot-2 SW-PILHA.14 #")).toBe("extreme-exos");
    expect(detectVendor("<HW-AGG-01>")).toBe("huawei-vrp");
    expect(detectVendor("[~HW-AGG-01-GigabitEthernet0/0/1]")).toBe("huawei-vrp");
  });

  it("saída comum não vira prompt", () => {
    expect(detectVendor("[OK]")).toBeNull();
    expect(detectVendor("Building configuration...")).toBeNull();
    expect(detectVendor("[admin@RB-01] >")).toBeNull();
    expect(detectVendor("")).toBeNull();
  });
});

describe("Highlighter (em pedaços)", () => {
  it("linha cortada entre dois pedaços é pintada inteira", () => {
    const h = new Highlighter();
    const saida = h.push("ip 192.0.") + h.push("2.1 is up\r\n") + h.flush();
    expect(saida).toBe(`ip ${cor(MAGENTA, "192.0.2.1")} is ${cor(BRIGHT_GREEN, "up")}\r\n`);
  });

  it("a linha incompleta espera; flush solta. Eco curto aparece na hora", () => {
    const h = new Highlighter();
    expect(h.push("\r\nPassword:")).toBe("\r\n");
    expect(h.pending).toBe(true);
    expect(h.flush()).toBe("Password:");
    expect(h.push("s")).toBe("s");
    expect(h.pending).toBe(false);
  });

  it("descobre o fabricante pelo prompt e passa a usar as regras dele", () => {
    const h = new Highlighter();
    expect(h.profileId).toBe("global");
    h.push("\r\n<HW-AGG-01>");
    h.flush();
    expect(h.profileId).toBe("huawei-vrp");
    expect(h.push("GE0/0/1  *down  down\r\n")).toContain(cor(BRIGHT_YELLOW, "*down"));
  });

  it("perfil escolhido não muda com o prompt", () => {
    const h = new Highlighter("cisco-iosxr");
    h.push("\r\n<HW-AGG-01>");
    h.flush();
    expect(h.profileId).toBe("cisco-iosxr");
  });

  it("sequência de escape cortada não é quebrada nem pintada por dentro", () => {
    const h = new Highlighter();
    const saida = h.push(`up ${ESC}[`) + h.push("1mdown\r\n") + h.flush();
    expect(saida).toBe(`${cor(BRIGHT_GREEN, "up")} ${ESC}[1m${cor(RED, "down")}\r\n`);
  });

  it("equipamento que já manda cor (MikroTik) fica como veio", () => {
    const h = new Highlighter();
    const mikrotik = `${ESC}[m${ESC}[32m/ip address${ESC}[m add address=192.0.2.1/24 interface=ether1\r\n`;
    expect(h.push(mikrotik)).toBe(mikrotik);
    expect(h.passthrough).toBe(true);
    expect(h.push("link down\r\n")).toBe("link down\r\n");
  });

  it("o texto nunca muda, só ganha cor", () => {
    const h = new Highlighter();
    const entrada = [
      "Interface              IP-Address      OK? Method Status                Protocol\r\n",
      "GigabitEthernet0/0     192.0.2.1       YES NVRAM  up                    up      \r\n",
      "GigabitEthernet0/1     unassigned      YES NVRAM  administratively down down    \r\n",
      "RT-01#",
    ];
    const saida = entrada.map((p) => h.push(p)).join("") + h.flush();
    expect(semCor(saida)).toBe(entrada.join(""));
  });
});

describe("entrada adversária não trava a tela", () => {
  const perfis = [profile("global"), ios, xr, exos, vrp, edge];
  const casos = [
    "x" + " ".repeat(60_000),
    "x " + "y ".repeat(30_000),
    "%".repeat(60_000),
    "1 " + "a ".repeat(30_000) + "E",
    ("x" + " ".repeat(2000) + "\r\n").repeat(30),
    ("1 " + "y ".repeat(1000) + "\r\n").repeat(30),
    ("%".repeat(2000) + "\r\n").repeat(30),
  ];
  it.each(casos.map((c, i) => [i, c] as const))("caso %i em menos de 300 ms", (_, texto) => {
    for (const rules of perfis) {
      const inicio = performance.now();
      highlightText(texto, rules);
      expect(performance.now() - inicio).toBeLessThan(300);
    }
  });

  it.each(["\r".repeat(65_536), "\r".repeat(65_535) + "\n", `${ESC}[`.repeat(32_768)])(
    "pedaço inteiro hostil, com e sem cor antes, em menos de 300 ms (%#)",
    (texto) => {
      for (const antes of ["", `${ESC}[32mok${ESC}[0m\r\n`]) {
        const h = new Highlighter();
        h.push(antes);
        const inicio = performance.now();
        h.push(texto);
        h.flush();
        expect(performance.now() - inicio).toBeLessThan(300);
      }
    },
  );

  it("ESC desconhecido (ESC ( B, ESC c) não segura o texto nem leva cor por dentro", () => {
    const h = new Highlighter();
    expect(h.push(`${ESC}(Bup\r\n`)).toBe(`${ESC}(B${cor(BRIGHT_GREEN, "up")}\r\n`);
    expect(h.push(`${ESC}c`)).toBe(`${ESC}c`);
  });
});

describe("horários e tempo de atividade (todos os fabricantes)", () => {
  it("uptime de Cisco, IOS XR, Huawei, Extreme e Linux", () => {
    expect(highlightText("RT-01 uptime is 3 weeks, 3 days, 19 hours, 59 minutes")).toBe(
      `RT-01 uptime is ${cor(BRIGHT_CYAN, "3 weeks, 3 days, 19 hours, 59 minutes")}`,
    );
    expect(highlightText("System uptime is 155 days, 2 hours, 50 minutes")).toBe(
      `System uptime is ${cor(BRIGHT_CYAN, "155 days, 2 hours, 50 minutes")}`,
    );
    expect(highlightText("HW-AGG-01 uptime is 0 week, 2 days, 3 hours, 4 minutes")).toContain(
      cor(BRIGHT_CYAN, "0 week, 2 days, 3 hours, 4 minutes"),
    );
    expect(
      highlightText("System UpTime:      12 days 3 hours 4 minutes 5 seconds", exos),
    ).toContain(cor(BRIGHT_CYAN, "12 days 3 hours 4 minutes 5 seconds"));
    expect(highlightText(" 01:45:35 up 18 days,  1:45, load average: 0.29, 0.42, 0.43")).toBe(
      ` ${cor(BRIGHT_CYAN, "01:45:35")} ${cor(BRIGHT_GREEN, "up")} ${cor(BRIGHT_CYAN, "18 days,  1:45")}, load average: 0.29, 0.42, 0.43`,
    );
    expect(highlightText(" 10:02:11 up  1:45,  2 users")).toContain(cor(BRIGHT_CYAN, "1:45"));
  });

  it("formato curto, datas e horas de log", () => {
    expect(highlightText("192.0.2.9  4 65000  10  12  0  0  0 1w2d  150")).toContain(
      cor(BRIGHT_CYAN, "1w2d"),
    );
    expect(highlightText("3d04h")).toBe(cor(BRIGHT_CYAN, "3d04h"));
    expect(highlightText("*Dec 18 10:15:00.123: %LINK-3-UPDOWN")).toContain(
      `${cor(BRIGHT_CYAN, "Dec 18")} ${cor(BRIGHT_CYAN, "10:15:00.123")}`,
    );
    expect(highlightText("Last reload 2026-12-18 10:00:00")).toContain(
      cor(BRIGHT_CYAN, "2026-12-18 10:00:00"),
    );
    expect(highlightText("built 18/12/2026")).toContain(cor(BRIGHT_CYAN, "18/12/2026"));
  });

  it("não confunde com endereço, MAC ou interface", () => {
    expect(highlightText("2001:db8::1 00:11:22:33:44:55 Gi0/1")).not.toContain(`${BRIGHT_CYAN}m`);
  });
});

describe("Extreme: link e porta sempre com cor", () => {
  it("pilha (Slot-1) e prompt com asterisco", () => {
    const h = new Highlighter();
    h.push("\r\n* Slot-1 SW-PILHA.3 # ");
    h.flush();
    expect(h.profileId).toBe("extreme-exos");
    const saida = h.push(
      "1:1   UPLINK   (0003)   E     A      10G    FULL\r\n2:5   Default   D     R\r\n",
    );
    expect(saida).toContain(`${cor(BRIGHT_GREEN, "E")}     ${cor(BRIGHT_GREEN, "A")}`);
    expect(saida).toContain(`${cor(BRIGHT_YELLOW, "D")}     ${cor(RED, "R")}`);
  });

  it("entrar no switch a partir de um roteador troca as regras", () => {
    const h = new Highlighter();
    h.push("\r\nRT-01#");
    h.flush();
    expect(h.profileId).toBe("cisco-ios");
    h.push("telnet 192.0.2.50\r\nlogin: ");
    h.flush();
    h.push("\r\n* SW-CORE.1 # ");
    h.flush();
    expect(h.profileId).toBe("extreme-exos");
  });

  it("ready no show ports information", () => {
    expect(highlightText("1         Em-------e--- ready    0", exos)).toContain(cor(RED, "ready"));
  });
});

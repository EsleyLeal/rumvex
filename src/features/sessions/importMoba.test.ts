import { describe, expect, it } from "vitest";

import { isMobaFile, mobaSummary, mobaToCsv } from "./importMoba";

// Arquivo fictício no formato do MobaXterm: só endereços de documentação (RFC 5737).
const SAMPLE = [
  "[Bookmarks]",
  "SubRep=",
  "ImgNum=42",
  "rtr-raiz=#109#0%192.0.2.1%22%%%-1%-1%%%22%%0%-1%0%%%-1%0%0%0%%1080%%0#MobaFont%10#0# #-1",
  "[Bookmarks_1]",
  "SubRep=LAB\\CIDADE UM",
  "ImgNum=41",
  "sw-lab-01=#98#1%192.0.2.10%23%usuario-que-nao-entra%%2%%%%%0%0%%1080%%#MobaFont%10#0# #-1",
  'rtr;"lab"=#109#0%192.0.2.11%2222%admin%%-1%-1%%%22#MobaFont#0# #-1',
  "console=#131#8%0%9600%3%0%0%1%2%COM1#MobaFont#0# #-1",
  "[Bookmarks_2]",
  "SubRep=TROUBLESHOOTING\\A/B",
  "ImgNum=41",
  "sw-lab-01 copia=#98#1%192.0.2.10%23%%%2#MobaFont#0# #-1",
  "rdp=#91#4%192.0.2.50%3389%%0#MobaFont#0# #-1",
  "",
].join("\r\n");

describe("isMobaFile", () => {
  it("reconhece pela extensão", () => {
    expect(isMobaFile("MobaXterm Sessions.mxtsessions")).toBe(true);
    expect(isMobaFile("SESSOES.MXTSESSIONS")).toBe(true);
    expect(isMobaFile("rumvex-sessoes.csv")).toBe(false);
  });
});

describe("mobaToCsv", () => {
  const result = mobaToCsv(SAMPLE);
  const lines = result.csv.trimEnd().split("\r\n");

  it("gera o CSV da importação com pasta, nome, endereço, porta e protocolo", () => {
    expect(lines).toEqual([
      "pasta;nome;endereco;porta;protocolo;atalhos",
      '"";"rtr-raiz";"192.0.2.1";"22";ssh;""',
      '"LAB/CIDADE UM";"sw-lab-01";"192.0.2.10";"23";telnet;"TROUBLESHOOTING/A-B"',
      '"LAB/CIDADE UM";"rtr;""lab""";"192.0.2.11";"2222";ssh;""',
    ]);
  });

  it("nunca leva o usuário (nem nada além de endereço e porta)", () => {
    expect(result.csv).not.toContain("usuario-que-nao-entra");
    expect(result.csv).not.toContain("admin");
    expect(result.csv).not.toContain("MobaFont");
  });

  it("sessão repetida vira atalho e outros tipos são contados", () => {
    expect(result.merged).toBe(1);
    expect([...result.skipped]).toEqual([
      ["Serial", 1],
      ["RDP", 1],
    ]);
  });

  it("liga a linha do CSV ao nome da sessão", () => {
    expect(result.names.get(2)).toBe("rtr-raiz");
    expect(result.names.get(4)).toBe('rtr;"lab"');
  });
});

describe("mobaToCsv com o mesmo host na raiz e numa pasta", () => {
  it("fica na pasta, porque atalho na raiz não existe", () => {
    const text = [
      "[Bookmarks]",
      "SubRep=",
      "solto=#109#0%192.0.2.20%22%%#MobaFont#0# #-1",
      "[Bookmarks_1]",
      "SubRep=LAB",
      "dentro=#109#0%192.0.2.20%22%%#MobaFont#0# #-1",
    ].join("\r\n");
    expect(mobaToCsv(text).csv.split("\r\n")[1]).toBe('"LAB";"solto";"192.0.2.20";"22";ssh;""');
  });
});

describe("mobaSummary", () => {
  it("explica atalhos, o que fica de fora e que não há senha", () => {
    expect(mobaSummary(mobaToCsv(SAMPLE))).toEqual([
      "1 sessão repetida do MobaXterm (mesmo equipamento em outra pasta) vira atalho, sem duplicar.",
      "Não entram (o Rumvex importa só SSH e Telnet): 1 Serial, 1 RDP.",
      "Usuários e senhas do MobaXterm não são importados: cada pessoa faz o próprio login.",
    ]);
  });
});

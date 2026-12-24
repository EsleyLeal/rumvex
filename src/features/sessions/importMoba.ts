/**
 * Sessões exportadas do MobaXterm (`.mxtsessions`) → o CSV que a importação já lê.
 *
 * O formato não é documentado pela Mobatek; o que vale aqui foi conferido num arquivo real:
 * INI com uma seção `[Bookmarks_N]` por pasta, `SubRep=` com o caminho (separado por `\`) e uma
 * linha `nome=#TIPO#campos` por sessão, campos separados por `%`. Para SSH (`#109#`) e Telnet
 * (`#98#`): campo 1 = endereço, campo 2 = porta.
 *
 * **Só esses dois campos são lidos.** Usuário, chave e o resto da linha ficam de fora, e nenhuma
 * senha passa por aqui: cada pessoa faz o próprio login, como no CSV.
 */

/** Tipos de sessão do MobaXterm que não importamos, pelo nome que aparece na prévia. */
const OTHER_TYPES: Record<string, string> = {
  "131": "Serial",
  "91": "RDP",
  "128": "VNC",
  "130": "FTP",
  "140": "SFTP",
};

/** Igual ao teto do backend (`MAX_SHORTCUTS`). */
const MAX_SHORTCUTS = 20;

const SESSION = /^#(\d+)#(.*)$/;

export function isMobaFile(fileName: string): boolean {
  return fileName.toLowerCase().endsWith(".mxtsessions");
}

export interface MobaConversion {
  /** CSV no formato da importação (`pasta;nome;endereco;porta;protocolo;atalhos`). */
  csv: string;
  /** Nome da sessão no Moba para cada linha do CSV (as linhas de erro da prévia usam isto). */
  names: Map<number, string>;
  /** Sessões repetidas (mesmo endereço, porta e protocolo) que viraram atalho. */
  merged: number;
  /** Sessões de outros tipos, puladas: "Serial" → 3. */
  skipped: Map<string, number>;
}

interface Row {
  folder: string;
  name: string;
  address: string;
  port: string;
  protocol: "ssh" | "telnet";
  shortcuts: string[];
}

/** `REDE\CIDADE` → `REDE/CIDADE`. `/` dentro do nome de uma pasta vira `-`, como no export. */
function folderPath(subRep: string): string {
  return subRep
    .split("\\")
    .map((part) => part.trim().replace(/[/|]/g, "-"))
    .filter((part) => part !== "")
    .join("/");
}

/** Campo do CSV sempre entre aspas: nome de pasta ou sessão pode ter `;`, `,` ou `"`. */
const quote = (value: string) => `"${value.replace(/"/g, '""')}"`;

export function mobaToCsv(text: string): MobaConversion {
  const rows: Row[] = [];
  const byKey = new Map<string, Row>();
  const skipped = new Map<string, number>();
  let merged = 0;
  let folder = "";

  for (const line of text.split(/\r?\n/)) {
    if (line.startsWith("[")) {
      folder = "";
      continue;
    }
    const eq = line.indexOf("=");
    if (eq <= 0) continue;
    const key = line.slice(0, eq);
    const value = line.slice(eq + 1);
    if (key === "SubRep") {
      folder = folderPath(value);
      continue;
    }
    const session = SESSION.exec(value);
    if (!session) continue;
    const [, type = "", rest = ""] = session;
    const protocol = type === "109" ? "ssh" : type === "98" ? "telnet" : null;
    if (!protocol) {
      const label = OTHER_TYPES[type] ?? "outro tipo";
      skipped.set(label, (skipped.get(label) ?? 0) + 1);
      continue;
    }
    // Só o primeiro bloco (até o próximo `#`) tem a conexão; dele, só endereço e porta.
    const fields = (rest.split("#")[0] ?? "").split("%");
    const address = (fields[1] ?? "").trim();
    const port = (fields[2] ?? "").trim();
    const name = key.trim();

    const id = `${protocol}|${address.toLowerCase()}|${port}`;
    const first = byKey.get(id);
    if (first && address !== "") {
      // Mesmo equipamento em outra pasta: atalho, não um host duplicado.
      merged += 1;
      if (first.folder === "") {
        // Estava solto na raiz e também numa pasta: fica na pasta (atalho na raiz não existe).
        first.folder = folder;
      } else if (
        folder !== first.folder &&
        !first.shortcuts.includes(folder) &&
        first.shortcuts.length < MAX_SHORTCUTS
      ) {
        first.shortcuts.push(folder);
      }
      continue;
    }
    const row: Row = { folder, name, address, port, protocol, shortcuts: [] };
    rows.push(row);
    if (address !== "") byKey.set(id, row);
  }

  const names = new Map<number, string>();
  const lines = ["pasta;nome;endereco;porta;protocolo;atalhos"];
  for (const row of rows) {
    // Linha 1 é o cabeçalho; nenhum campo tem quebra de linha, então linha = posição + 2.
    names.set(lines.length + 1, row.name);
    lines.push(
      [
        quote(row.folder),
        quote(row.name),
        quote(row.address),
        quote(row.port),
        row.protocol,
        // Atalho para a raiz não existe na árvore: só pastas.
        quote(row.shortcuts.filter((path) => path !== "").join(" | ")),
      ].join(";"),
    );
  }
  return { csv: lines.join("\r\n") + "\r\n", names, merged, skipped };
}

const count = (n: number, um: string, varios: string) => `${n} ${n === 1 ? um : varios}`;

/** Frases extras da prévia: repetidas que viram atalho e tipos que ficam de fora. */
export function mobaSummary(conversion: MobaConversion): string[] {
  const lines: string[] = [];
  if (conversion.merged > 0) {
    lines.push(
      `${count(conversion.merged, "sessão repetida", "sessões repetidas")} do MobaXterm ` +
        "(mesmo equipamento em outra pasta) " +
        `${conversion.merged === 1 ? "vira atalho" : "viram atalhos"}, sem duplicar.`,
    );
  }
  if (conversion.skipped.size > 0) {
    const parts = [...conversion.skipped].map(([label, n]) => `${n} ${label}`);
    lines.push(`Não entram (o Rumvex importa só SSH e Telnet): ${parts.join(", ")}.`);
  }
  lines.push("Usuários e senhas do MobaXterm não são importados: cada pessoa faz o próprio login.");
  return lines;
}

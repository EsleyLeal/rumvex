/**
 * Captura da configuração para o backup: junta a saída do comando, responde às pausas de
 * paginação ("--More--") e percebe quando o prompt volta. Só lógica: quem manda e recebe é o
 * `runBackup`.
 */

import type { VendorId } from "../terminal/highlight/profiles";

/** Comandos de backup conhecidos, por fabricante. */
export const BACKUP_COMMANDS = [
  { command: "show running-config", label: "Cisco IOS / IOS-XE / IOS-XR" },
  { command: "display current-configuration", label: "Huawei (VRP, OLT)" },
  { command: "show configuration", label: "Extreme EXOS, Ubiquiti EdgeOS, VyOS, Juniper" },
  { command: "export", label: "MikroTik RouterOS" },
  { command: "show", label: "Fortinet FortiOS" },
  { command: "admin display-config", label: "Nokia SR OS" },
] as const;

/**
 * Maior saída aceita (caracteres): acima disso, para e não salva nada. Metade do teto do backend
 * (32 MB em bytes): com acentos, um caractere pode ocupar 2 bytes.
 */
export const MAX_BACKUP_CHARS = 16 * 1024 * 1024;
/** Coluna máxima ao desenhar: `ESC[999999999C` de um equipamento hostil não aloca memória. */
const MAX_COL = 4096;
/** Só o fim da saída é olhado a cada pedaço (pausa, pergunta, prompt): custo fixo por pedaço. */
const TAIL = 512;

/** Prompt do MikroTik: `[admin@RB-01] >`. */
const ROUTEROS = /^\[[^[\]@\s]+@[^[\]]+\] ?[^\s>]*>$/;
/** Prompt do Huawei VRP: `<HW-01>` ou `[HW-01]` / `[~HW-01-GigabitEthernet0/0/1]`. */
const HUAWEI = /^(?:<[^<>\s]+>|\[[~*]?[^[\]\s]+\])$/;

/** Prompt do Juniper (`noc@RTR-01>`) e do EdgeOS/VyOS (`noc@RTR-01:~$`). */
const SHOW_CONFIGURATION = /^[\w.-]+@[\w.-]+(?:>|:~\$)$/;
/** Prompt do Nokia SR OS: `A:RTR-01#`, `*A:RTR-01#` (A a D = placa de controle ativa). */
const SROS = /^\*?[A-D]:[\w.@-]+#$/;
/** Prompt do Fortinet: `FW-01 #`, `FW-01 $`, `FW-01 (global) #`. O Extreme (`SW.1 #`) não. */
const FORTINET = /^(?![\w.-]+\.\d+ )[A-Za-z][\w.-]*(?: \([\w.-]+\))? [#$]$/;

/** Fabricante pelo destaque de cores, quando já foi reconhecido. */
export type BackupVendor = VendorId | null;

/** Comando sugerido para o prompt e o fabricante reconhecido. */
export function suggestCommand(prompt: string, vendor: BackupVendor): string {
  const text = prompt.trim();
  if (ROUTEROS.test(text)) return "export";
  if (vendor === "huawei-vrp" || HUAWEI.test(text)) return "display current-configuration";
  if (vendor === "extreme-exos" || vendor === "edgeos") return "show configuration";
  if (SHOW_CONFIGURATION.test(text)) return "show configuration";
  if (SROS.test(text)) return "admin display-config";
  if (FORTINET.test(text)) return "show";
  return "show running-config";
}

/** A linha parece um prompt de comando (não uma pergunta nem saída solta). */
export function isPrompt(line: string): boolean {
  const text = line.trim();
  return text.length > 0 && text.length <= 128 && /[#>$\]]$/.test(text);
}

// eslint-disable-next-line no-control-regex -- sequências de escape do terminal
const ANSI = /\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[ -/]*[0-~])/g;
/** Sequências do terminal, uma por vez (CSI com parâmetros, OSC, ESC simples, CR/LF/BS, texto). */
const TOKEN =
  // eslint-disable-next-line no-control-regex -- sequências de escape do terminal
  /\x1b\[([0-?]*)[ -/]*([@-~])|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[ -/]*[0-~]|[\r\n\b]|[^\x1b\r\n\b]+/g;

/** Pausas de paginação: Cisco, Huawei, EXOS, MikroTik e parecidos. */
const PAGER = [
  /-- ?\(? ?more\b[^\n]*$/i,
  /press\s*<?space>?\s*to continue[^\n]*$/i,
  /\(more\)\s*$/i,
  /-- \[q quit\|[^\n]*$/i,
  // Nokia SR OS, TP-Link, Fiberhome.
  /press any key to continue\b[^\n]*$/i,
  // EdgeOS e VyOS paginam com o `less`: a pausa é só um `:` na linha.
  /(?:^|\n):$/,
];
/** Pergunta de parâmetro da OLT Huawei: `{ <cr>|ont<K>|port<K> }:` → Enter. */
const PARAMETERS = /\{\s*<cr>[^{}\n]*\}:\s*$/i;

const isPager = (line: string) => PAGER.some((re) => re.test(line));

/**
 * Desenha o texto como um terminal faria, linha por linha: `\r` volta ao começo, `\b` e
 * `ESC[nD` voltam o cursor, `ESC[K` apaga até o fim. Assim a pausa "--More--" apagada pelo
 * equipamento some do arquivo, como some da tela.
 */
export function renderLines(text: string): string[] {
  const lines: string[] = [];
  let line: string[] = [];
  let col = 0;
  for (const match of text.matchAll(TOKEN)) {
    const [token, params, final] = match;
    if (final !== undefined) {
      const n = Math.min(MAX_COL, Math.max(1, Number.parseInt(params || "1", 10) || 1));
      if (final === "D") col = Math.max(0, col - n);
      else if (final === "C") col = Math.min(MAX_COL, col + n);
      else if (final === "G") col = n - 1;
      else if (final === "K") {
        if (params === "" || params === "0") line.length = Math.min(line.length, col);
        else if (params === "2") line = [];
      }
      continue;
    }
    if (token === "\n") {
      lines.push(line.join("").trimEnd());
      line = [];
      col = 0;
    } else if (token === "\r") col = 0;
    else if (token === "\b") col = Math.max(0, col - 1);
    else if (token.startsWith("\x1b")) continue;
    else {
      for (const ch of token) {
        if (ch < " " && ch !== "\t") continue;
        if (col >= MAX_COL) break;
        while (line.length < col) line.push(" ");
        line[col++] = ch;
      }
    }
  }
  lines.push(line.join("").trimEnd());
  return lines;
}

export type PushResult =
  | { kind: "more" }
  /** Responder ao equipamento (espaço na paginação, Enter na pergunta de parâmetro). */
  | { kind: "reply"; text: string }
  | { kind: "done" }
  | { kind: "tooBig" };

/** Junta a saída de um comando até o prompt voltar. */
export class BackupCapture {
  private raw = "";
  /** Onde estava a saída quando respondemos à última pausa: a mesma pausa não conta duas vezes. */
  private repliedAt = 0;
  /** Enter na pergunta de parâmetro: uma vez só, logo depois do comando. */
  private paramReplied = false;
  /** Já chegou alguma quebra de linha (o eco do comando): o prompt de antes não conta. */
  private sawNewline = false;
  private readonly prompt: string;
  private readonly command: string;

  constructor(prompt: string, command: string) {
    this.prompt = prompt.trim();
    this.command = command.trim();
  }

  push(text: string): PushResult {
    this.raw += text;
    if (this.raw.length > MAX_BACKUP_CHARS) return { kind: "tooBig" };
    if (text.includes("\n")) this.sawNewline = true;
    const tailStart = Math.max(0, this.raw.length - TAIL);
    const start = Math.max(tailStart, this.raw.lastIndexOf("\n", this.raw.length) + 1);
    const lastLine = renderLines(this.raw.slice(start))[0] ?? "";
    // O que chegou depois da última resposta (só o fim): a mesma pausa não conta duas vezes.
    const fresh = () => this.raw.slice(Math.max(this.repliedAt, tailStart)).replace(ANSI, "");
    // A pausa precisa estar na última linha e ter chegado depois da última resposta.
    if (isPager(lastLine) && isPager(fresh())) {
      this.repliedAt = this.raw.length;
      return { kind: "reply", text: " " };
    }
    if (
      !this.paramReplied &&
      this.raw.length < 4096 &&
      PARAMETERS.test(lastLine) &&
      PARAMETERS.test(fresh())
    ) {
      this.paramReplied = true;
      this.repliedAt = this.raw.length;
      return { kind: "reply", text: "\r" };
    }
    if (this.sawNewline && lastLine.trim() === this.prompt) return { kind: "done" };
    return { kind: "more" };
  }

  /**
   * A configuração limpa: sem o eco do comando, sem o prompt do fim, sem as pausas e sem
   * sequências de escape. Linhas com `\r\n` (Bloco de Notas).
   */
  result(): string {
    const lines = renderLines(this.raw);
    // Eco do comando (e o que sobrou do prompt na mesma linha) e o prompt do fim.
    if (lines.length > 0 && (lines[0] ?? "").includes(this.command)) lines.shift();
    if (lines.length > 0 && (lines[lines.length - 1] ?? "").trim() === this.prompt) lines.pop();
    const kept = lines.filter((l) => !isPager(l) && !PARAMETERS.test(l));
    while (kept.length > 0 && kept[0]?.trim() === "") kept.shift();
    while (kept.length > 0 && kept[kept.length - 1]?.trim() === "") kept.pop();
    return kept.join("\r\n") + (kept.length > 0 ? "\r\n" : "");
  }
}

/**
 * A configuração termina como o fabricante termina (`end` no Cisco, `return` no Huawei)? Se não,
 * pode ter parado antes (ex.: uma linha igual ao prompt no meio da configuração).
 */
export function looksComplete(command: string, content: string): boolean {
  const lines = content.split("\r\n").filter((l) => l.trim() !== "");
  const last = (lines[lines.length - 1] ?? "").trim().toLowerCase();
  const verb = command.trim().toLowerCase();
  if (/^(sh|sho|show) run/.test(verb)) return last === "end";
  if (/^(dis|disp|display) cur/.test(verb)) return last === "return";
  return true;
}

/** Saída que não é configuração: erro do equipamento ou quase nada. */
export function looksRefused(content: string): boolean {
  const lines = content.split("\r\n").filter((l) => l.trim() !== "");
  if (lines.length < 3) return true;
  const first = (lines[0] ?? "").trim();
  return /^(%|\^|error:|unrecognized command|invalid input|syntax error)/i.test(first);
}

/** Primeiras palavras aceitas num comando de backup digitado ("Outro…"). */
const BACKUP_VERBS = ["show", "sh", "sho", "display", "dis", "disp", "export", "/export", "admin"];

/**
 * Comando aceito para backup: só leitura (mesma regra do comando de depois do login) e que
 * mostra algo (`show`, `display`, `export`). Nada que mude o equipamento.
 */
export function isBackupCommand(command: string, readOnly: (c: string) => boolean): boolean {
  const text = command.trim();
  if (text === "" || text.length > 100 || !readOnly(text)) return false;
  const first = text.toLowerCase().split(/\s+/)[0] ?? "";
  return BACKUP_VERBS.includes(first);
}

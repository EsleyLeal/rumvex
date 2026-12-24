import type { Device } from "./devices";

/** Comandos aceitos em silêncio (o backup do Rumvex e o hábito de quem usa). */
const SILENT =
  /^(terminal (length|width) \d+|screen-length \d+ temporary|disable clipaging|enable)$/;

/** Acha o comando, aceitando abreviação por palavra (`sh ip int br`), como nos equipamentos. */
export function findCommand(device: Device, typed: string): string | "ambiguous" | null {
  const words = typed.toLowerCase().split(/\s+/);
  const names = Object.keys(device.commands);
  const exact = names.find((name) => name === words.join(" "));
  if (exact) return exact;
  const matches = names.filter((name) => {
    const parts = name.split(" ");
    return parts.length === words.length && words.every((w, i) => parts[i]?.startsWith(w));
  });
  return matches.length > 1 ? "ambiguous" : (matches[0] ?? null);
}

export interface ShellIo {
  output: (text: string) => void;
  exit: () => void;
}

/** Terminal de mentira: eco, edição simples, histórico e respostas prontas de `devices.ts`. */
export class DemoShell {
  private line = "";
  private history: string[] = [];
  private cursor = 0;
  /** Telnet: o que o equipamento está pedindo antes do prompt. */
  private stage: "username" | "password" | "ready" = "ready";
  private closed = false;

  constructor(
    private readonly device: Device,
    private readonly io: ShellIo,
  ) {}

  start(askLogin = false) {
    if (askLogin) {
      this.stage = "username";
      this.print("\nUsername: ");
      return;
    }
    this.welcome();
  }

  close() {
    this.closed = true;
  }

  input(data: string) {
    if (data === "\x1b[A" || data === "\x1b[B") {
      this.recall(data === "\x1b[A" ? -1 : 1);
      return;
    }
    if (data.startsWith("\x1b")) return;
    for (const char of data) {
      if (this.closed) return;
      if (char === "\r" || char === "\n") this.enter();
      else if (char === "\x7f" || char === "\b") this.erase();
      else if (char === "\x03") {
        this.line = "";
        this.print("^C\n" + this.device.prompt);
      } else if (char === "?" && this.stage === "ready") this.help();
      else if (char >= " ") {
        this.line += char;
        if (this.stage !== "password") this.print(char);
      }
    }
  }

  private print(text: string) {
    if (!this.closed) this.io.output(text.replace(/\n/g, "\r\n"));
  }

  private welcome() {
    this.print(
      "\n*** DEMONSTRAÇÃO: equipamento e dados fictícios. Digite ? para ver os comandos ***\n\n",
    );
    const { first, prompt } = this.device;
    if (first) this.print(`${prompt}${first}\n${this.device.commands[first] ?? ""}\n\n`);
    this.print(prompt);
  }

  private erase() {
    if (this.line === "") return;
    this.line = this.line.slice(0, -1);
    if (this.stage !== "password") this.print("\b \b");
  }

  private recall(step: number) {
    if (this.stage !== "ready") return;
    const next = this.cursor + step;
    if (next < 0 || next > this.history.length) return;
    this.cursor = next;
    this.print("\b \b".repeat(this.line.length));
    this.line = this.history[next] ?? "";
    this.print(this.line);
  }

  private help() {
    const names = Object.keys(this.device.commands).map((name) => `  ${name}`);
    this.print(`?\n${names.join("\n")}\n  exit\n\n${this.device.prompt}${this.line}`);
  }

  private enter() {
    const typed = this.line.trim();
    this.line = "";
    this.print("\n");
    if (this.stage === "username") {
      this.stage = "password";
      this.print("Password: ");
      return;
    }
    if (this.stage === "password") {
      this.stage = "ready";
      this.welcome();
      return;
    }
    if (typed !== "") {
      this.history.push(typed);
      if (/^(exit|quit|logout)$/i.test(typed)) {
        this.io.exit();
        this.closed = true;
        return;
      }
      this.print(this.answer(typed));
    }
    this.cursor = this.history.length;
    this.print(this.device.prompt);
  }

  private answer(typed: string): string {
    const found = findCommand(this.device, typed);
    if (found === "ambiguous") return `% Ambiguous command: "${typed}"\n`;
    if (found !== null) return `${this.device.commands[found]}\n`;
    if (SILENT.test(typed.toLowerCase())) return "";
    return `% Unknown command: fora da demonstração. Digite ? para ver a lista.\n`;
  }
}

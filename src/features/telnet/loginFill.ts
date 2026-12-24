import type { LoginField } from "../../ipc/telnet";

/** O que a linha do cursor pede. Só o fim da linha conta: "Password:" no meio de um texto não. */
export type PromptKind = "username" | "password";

export function promptKind(line: string): PromptKind | null {
  const text = line.trimEnd();
  // Troca de senha (`New password:`, `Confirm password:`): a salva nunca vai para lá.
  if (/\b(new|old|current|re-?enter|retype|confirm|verify|nova|atual|confirm[ae])\b/i.test(text)) {
    return null;
  }
  // Linha curta e sem prompt antes: `R1(config)#username x password:` (comando pela metade) não é
  // pedido de senha.
  // `(1-32 chars)` depois da palavra: dica de tamanho de alguns fabricantes.
  // `>>User name:` / `>>User password:`: OLT Huawei (MA56xx/MA58xx).
  if (/^(>>\s?)?[^#>()$]{0,30}(pass ?word|senha|secret)(\([^()]{0,20}\))?\s*:$/i.test(text)) {
    return "password";
  }
  if (
    /^(>>\s?)?[^#>()$]{0,30}(user ?name|user|login ?name|login|usu[aá]rio)(\([^()]{0,20}\))?\s*:$/i.test(
      text,
    )
  ) {
    return "username";
  }
  return null;
}

export type FillResult =
  | "done"
  /** A tela não mostra pedido de login (ou, no enable, um prompt com `>`). */
  | "noPrompt"
  /** Mandou o usuário, mas o equipamento não pediu a senha a tempo. */
  | "noPasswordPrompt"
  /** O equipamento pede uma senha que não está salva. */
  | "noPassword"
  | "alreadyEnabled"
  | "cancelled";

/** O que o preenchimento usa da aba. Injetado para testar sem terminal. */
export interface FillIo {
  /** Texto da linha onde está o cursor, depois de a tela mostrar tudo o que já chegou. */
  readLine(): Promise<string>;
  /** Digita parte do login salvo (o backend tira a senha do cofre). */
  send(field: LoginField): Promise<void>;
  /** Digita um comando comum. */
  sendText(text: string): Promise<void>;
  /**
   * Roda um comando de leitura passando as pausas "--More--" até o prompt voltar (comando de
   * depois do login). Sem isto, o comando é só digitado.
   */
  runCommand?(command: string): Promise<void>;
  sleep(ms: number): Promise<void>;
  /** A aba fechou ou a sessão mudou. */
  cancelled(): boolean;
}

/** Quanto esperar o equipamento pedir a senha. */
export const PROMPT_WAIT_MS = 10_000;
const POLL_MS = 150;

async function waitForPassword(io: FillIo): Promise<FillResult | null> {
  for (let waited = 0; waited < PROMPT_WAIT_MS; waited += POLL_MS) {
    await io.sleep(POLL_MS);
    if (io.cancelled()) return "cancelled";
    if (promptKind(await io.readLine()) === "password") return null;
  }
  return "noPasswordPrompt";
}

/**
 * Preenche o login que a tela está pedindo, **uma vez**: usuário (se pedido) e senha (só quando o
 * equipamento pedir). Se o login for recusado, nada é repetido: o usuário vê e decide.
 */
export async function fillLogin(io: FillIo, hasPassword: boolean): Promise<FillResult> {
  const kind = promptKind(await io.readLine());
  if (kind === null) return "noPrompt";
  if (kind === "username") {
    await io.send("username");
    if (!hasPassword) return "done";
    const waited = await waitForPassword(io);
    if (waited) return waited;
  } else if (!hasPassword) {
    return "noPassword";
  }
  await io.send("password");
  return "done";
}

/** Entra no modo `enable`: digita o comando se o prompt termina em `>`, e a senha quando pedida. */
export async function fillEnable(io: FillIo): Promise<FillResult> {
  const line = (await io.readLine()).trimEnd();
  if (promptKind(line) !== "password") {
    if (line.endsWith("#")) return "alreadyEnabled";
    if (!line.endsWith(">")) return "noPrompt";
    await io.sendText("enable\r");
    const waited = await waitForPassword(io);
    if (waited) return waited;
  }
  await io.send("enable");
  return "done";
}

/** Texto curto para a faixa, ou `null` quando deu certo. */
export function fillMessage(result: FillResult, field: "login" | "enable"): string | null {
  switch (result) {
    case "done":
    case "cancelled":
      return null;
    case "noPrompt":
      return field === "login"
        ? "O equipamento ainda não pediu o login."
        : "Entre primeiro: o enable sai do prompt com >.";
    case "noPasswordPrompt":
      return "O equipamento não pediu a senha. Se precisar, digite no terminal.";
    case "noPassword":
      return "Esse login não tem senha salva: digite no terminal.";
    case "alreadyEnabled":
      return "Já está no modo enable (#).";
  }
}

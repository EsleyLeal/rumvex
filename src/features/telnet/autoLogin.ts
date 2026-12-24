import { fillEnable, fillLogin, type FillIo, promptKind } from "./loginFill";

/** O que o login automático precisa saber do login salvo (nunca a senha). */
export interface AutoCredential {
  hasPassword: boolean;
  hasEnable: boolean;
  /** Comando digitado depois de entrar (ex.: `show run`). */
  afterLogin: string | null;
}

const POLL_MS = 150;
/** Quanto esperar o equipamento pedir o login depois de conectar. */
export const LOGIN_WAIT_MS = 60_000;
/** Quanto esperar a resposta depois de mandar a senha. */
export const OUTCOME_WAIT_MS = 20_000;
/** Ainda no mesmo pedido de senha depois disto: o equipamento pediu de novo (senha recusada). */
export const SAME_PROMPT_MS = 8_000;
/**
 * Pedido de login de volta só conta como recusa se ficar parado na tela por este tempo. O
 * RouterOS, logo depois da senha, testa o tamanho do terminal e devolve o cursor por um instante
 * à linha do `Password:` antes do logo: lido nesse instante, parecia login recusado.
 */
export const REPROMPT_STABLE_MS = 1_200;

/** Prompt do MikroTik (RouterOS): `[admin@RB-01] >`, `[admin@RB-01] /ip/address>`. */
const ROUTEROS = /^\[[^[\]@\s]+@[^[\]]+\] ?[^\s>]*>$/;

/** Prompt do EdgeRouter (EdgeOS) e do VyOS, igual ao de um Linux: `admin@RTR-01:~$`. */
const EDGEOS = /^[\w.-]+@[\w.-]+:[~/][^\s$]*\$$/;

/** Prompt do Fortinet para usuário só de leitura: `FW-01 $`, `FW-01 (global) $`. */
const FORTINET = /^[A-Za-z][\w.-]*(?: \([\w.-]+\))? \$$/;

/**
 * Prompt de comando na linha do cursor: `SW-01#`, `Router>`, `<HUAWEI>`. MikroTik, EdgeOS e Fortinet contam como
 * `#`: não têm `enable` (o que o usuário pode fazer vem do grupo dele), então nunca se digita
 * `enable` neles, e o comando de depois do login vale direto.
 */
export function shellPrompt(line: string): ">" | "#" | null {
  const text = line.trimEnd();
  if (text.length === 0 || text.length > 80 || promptKind(text) !== null) return null;
  // Moldura de aviso (`#####`, `# Acesso restrito #`) lida no meio do caminho não é prompt.
  if (text.startsWith("#")) return null;
  if (ROUTEROS.test(text) || EDGEOS.test(text) || FORTINET.test(text)) return "#";
  if (text.endsWith("#")) return "#";
  if (text.endsWith(">")) return ">";
  return null;
}

/** Prompt de um Linux (ou de quem parece um): nele, `sh run` executaria o arquivo `run`. */
const UNIX_SHELL = /\$$|^#$|^[\w.-]+@[\w.-]+:[~/].*#$|^\[[^\]]+ [^\]]+\]#$/;

/**
 * Prompt de comando que ficou parado na linha do cursor: um instante da tela não decide (aviso de
 * entrada pela metade). `#` sozinho (BusyBox) também pode ser moldura de aviso: espera mais.
 */
function stableShell(): (line: string) => ">" | "#" | null {
  let last = "";
  let held = 0;
  return (line) => {
    const bare = line.trim() === "#";
    const shell = bare ? "#" : shellPrompt(line);
    held = shell !== null && line === last ? held + POLL_MS : 0;
    last = line;
    return held >= (bare ? REPROMPT_STABLE_MS : POLL_MS) ? shell : null;
  };
}

export type WatchResult = "loginPrompt" | "shell" | "timeout" | "cancelled";

/** Espera a tela pedir usuário ou senha. Se cair direto num prompt de comando, não há login. */
export async function waitForLoginPrompt(
  io: FillIo,
  limitMs = LOGIN_WAIT_MS,
): Promise<WatchResult> {
  const settled = stableShell();
  for (let waited = 0; waited <= limitMs; waited += POLL_MS) {
    if (io.cancelled()) return "cancelled";
    const line = await io.readLine();
    if (promptKind(line) !== null) return "loginPrompt";
    if (settled(line) !== null) return "shell";
    await io.sleep(POLL_MS);
  }
  return "timeout";
}

type Outcome = ">" | "#" | "refused" | "timeout" | "cancelled";

/**
 * Depois de mandar uma senha: o equipamento deixou entrar (prompt `>`/`#`) ou pediu login de
 * novo (recusado). Nada é repetido aqui.
 */
async function waitOutcome(io: FillIo): Promise<Outcome> {
  const first = promptKind(await io.readLine());
  let left = first === null;
  /** Há quanto tempo um pedido de login (de volta) está parado na linha do cursor. */
  let reprompt = 0;
  const settled = stableShell();
  for (let waited = 0; waited <= OUTCOME_WAIT_MS; waited += POLL_MS) {
    await io.sleep(POLL_MS);
    if (io.cancelled()) return "cancelled";
    const line = await io.readLine();
    const kind = promptKind(line);
    if (kind === null) {
      left = true;
      reprompt = 0;
      const shell = settled(line);
      if (shell) return shell;
    } else if (left || kind !== first) {
      reprompt += POLL_MS;
      if (reprompt >= REPROMPT_STABLE_MS) return "refused";
    } else if (waited >= SAME_PROMPT_MS) {
      // Ainda no mesmo pedido: senha recusada na mesma linha, ou AAA lento. Não dá para saber.
      return "timeout";
    }
  }
  return "timeout";
}

export type AutoResult =
  | "done"
  /** Usuário ou senha recusados: o equipamento pediu o login de novo. */
  | "refused"
  | "enableRefused"
  /** A tela não pede login (já passou, ou o usuário digitou). */
  | "noPrompt"
  | "noPasswordPrompt"
  /** O equipamento pede senha e o login não tem senha salva. */
  | "noPassword"
  | "timeout"
  | "cancelled";

/**
 * Entra com o login salvo, **uma tentativa**: usuário e senha quando a tela pedir; `enable` se o
 * login tiver a senha dele; e o comando de depois (ex.: `show run`) no prompt final.
 */
export async function autoLogin(io: FillIo, credential: AutoCredential): Promise<AutoResult> {
  const login = await fillLogin(io, credential.hasPassword);
  if (login !== "done") return login === "alreadyEnabled" ? "noPrompt" : login;
  // Sem senha salva, o resto do login é com o usuário.
  if (!credential.hasPassword) return "done";

  let shell = await waitOutcome(io);
  if (shell !== ">" && shell !== "#") return shell;

  if (shell === ">" && credential.hasEnable) {
    const enable = await fillEnable(io);
    if (enable === "cancelled") return "cancelled";
    if (enable === "done") {
      const after = await waitOutcome(io);
      if (after === "cancelled" || after === "timeout") return after;
      if (after !== "#") return "enableRefused";
      shell = "#";
    } else if (enable !== "alreadyEnabled") {
      return "enableRefused";
    }
  }

  if (credential.afterLogin && (shell === "#" || !credential.hasEnable)) {
    if (io.cancelled()) return "cancelled";
    // O backend já recusa ao salvar; de novo aqui: um Enter no meio viraria dois comandos.
    if (!isReadOnlyCommand(credential.afterLogin)) return "done";
    // Num Linux, `sh run` executaria o arquivo `run`: num prompt parecido, só `show` por extenso.
    if (
      UNIX_SHELL.test((await io.readLine()).trim()) &&
      !/^show(\s|$)/i.test(credential.afterLogin)
    )
      return "done";
    if (io.runCommand) {
      // Passa as páginas sozinho; se o usuário digitar ou o equipamento parar, só deixa de passar.
      await io.runCommand(credential.afterLogin).catch(() => undefined);
    } else {
      await io.sendText(`${credential.afterLogin}\r`);
    }
  }
  return "done";
}

/**
 * Mesma regra do backend (`after_login_command`): uma linha, sem `;`, e só comando que mostra
 * (`show`, `display`, `terminal length`, `export` do MikroTik). Conferida de novo antes de digitar.
 */
export function isReadOnlyCommand(command: string): boolean {
  // Nada de shell nem de redirecionar para arquivo (`>`, `$(...)`, aspas, crase).
  if (/\p{Cc}/u.test(command) || /[;><&$`"'\\]/.test(command)) return false;
  const [base = "", ...filters] = command.trim().toLowerCase().split("|");
  // Pipe só com filtro de leitura: `redirect`, `tee`, `append` gravam no equipamento.
  if (!filters.every(isReadOnlyFilter)) return false;
  const [first = "", second = "", ...rest] = base.trim().split(/\s+/);
  // O primeiro argumento é uma palavra-chave (`run`, `interface`): `sh -c ...` ou `sh script.sh`
  // num servidor Linux executariam qualquer coisa.
  if (second.startsWith("-") || /[/.]/.test(second)) return false;
  // MikroTik: `export` só com opções de formato (`file=` gravaria um arquivo na RB).
  if (first === "export" || first === "/export") {
    return [second, ...rest].every((w) => ["", "terse", "verbose", "compact"].includes(w));
  }
  // Nokia SR OS: só esse `admin` mostra a configuração; os outros mexem no equipamento.
  if (first === "admin") return second === "display-config" && rest.length === 0;
  if (["show", "sh", "sho", "display", "dis", "disp", "screen-length"].includes(first)) return true;
  return (first === "terminal" || first === "term") && /^(len|wid)/.test(second);
}

/** Filtro depois do `|` que só filtra a tela (include, exclude, begin, section, count, no-more). */
function isReadOnlyFilter(segment: string): boolean {
  const word = segment.trim().split(/\s+/)[0] ?? "";
  if (word === "") return false;
  if (word === "no-more") return true;
  return ["include", "exclude", "begin", "section", "count"].some((f) => f.startsWith(word));
}

/**
 * O que fazer com o login do host depois de uma tentativa:
 * - escolhido na janela: lembra **só** se o equipamento aceitou (`done`);
 * - lembrado no host: esquece se foi recusado, para a próxima conexão não digitar a senha
 *   errada de novo (evita bloquear a conta). `timeout` também esquece: ele só vem depois de a
 *   senha (ou a do enable) ter sido digitada, e há equipamento que recusa pedindo a senha de
 *   novo na mesma linha (não dá para separar de AAA lento). Na dúvida, a próxima conexão
 *   pergunta.
 * Cancelado ou erro: não mexe.
 */
export function rememberAfter(
  result: AutoResult | null,
  source: "chosen" | "remembered",
): "remember" | "forget" | "keep" {
  if (source === "chosen") return result === "done" ? "remember" : "keep";
  return result === "refused" || result === "timeout" ? "forget" : "keep";
}

/** Texto curto para a faixa da aba, ou `null` quando não há o que dizer. */
export function autoMessage(result: AutoResult): string | null {
  switch (result) {
    case "done":
    case "cancelled":
    case "refused":
    case "noPrompt":
      return null;
    case "enableRefused":
      return "O equipamento recusou a senha do enable. Corrija em ⚙ Configurações → Credenciais → Editar.";
    case "noPasswordPrompt":
      return "O equipamento não pediu a senha: continue no terminal.";
    case "noPassword":
      return "Esse login não tem senha salva: digite no terminal.";
    case "timeout":
      return "O equipamento não respondeu ao login: confira o terminal.";
  }
}

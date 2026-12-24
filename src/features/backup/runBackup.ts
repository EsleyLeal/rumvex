import { isReadOnlyCommand } from "../telnet/autoLogin";
import { BackupCapture, isBackupCommand, isPrompt, looksComplete, looksRefused } from "./capture";

/** Sem nenhuma saída nesse tempo: o equipamento parou de responder. */
export const IDLE_MS = 45_000;
/** Tempo máximo de um backup. */
export const TOTAL_MS = 10 * 60_000;
/** O prompt precisa ficar parado esse tempo para contar como fim (não uma linha da config). */
export const SETTLE_MS = 500;

/** Motivo de um backup não terminar. A mensagem vai para a tela. */
export class BackupError extends Error {}

export interface BackupResult {
  content: string;
  /** Terminou como o fabricante termina (`end`, `return`): senão, pode estar incompleto. */
  complete: boolean;
}

export interface BackupIo {
  /** Linha do cursor agora (o prompt). */
  currentLine(): Promise<string>;
  /** Manda texto ao equipamento (pela mesma fila do teclado). */
  send(text: string): Promise<void>;
  /** Recebe a saída crua; devolve a função que para de receber. */
  onOutput(listener: (bytes: Uint8Array) => void): () => void;
  /** Muda quando o usuário digita no terminal. */
  typed(): number;
}

/**
 * Manda `command` e passa as pausas de paginação sozinho até o prompt voltar. Devolve a captura
 * (a saída junta). Para se o usuário digitar, se o equipamento parar de responder ou se
 * `signal` cancelar. Não confere o comando: quem chama garante que é só leitura.
 */
export async function runPaged(
  io: BackupIo,
  command: string,
  signal?: AbortSignal,
  now: () => number = Date.now,
): Promise<BackupCapture> {
  const prompt = (await io.currentLine()).trimEnd();
  if (!isPrompt(prompt)) {
    throw new BackupError(
      "O terminal não está no prompt do equipamento. Espere terminar o que está rodando e tente de novo.",
    );
  }
  const typedBase = io.typed();
  const capture = new BackupCapture(prompt, command);
  const decoder = new TextDecoder();
  const started = now();
  let lastData = now();

  return new Promise<BackupCapture>((resolve, reject) => {
    let settle: ReturnType<typeof setTimeout> | null = null;
    let finished = false;
    const finish = (error: BackupError | null) => {
      if (finished) return;
      finished = true;
      stop();
      clearInterval(watch);
      if (settle !== null) clearTimeout(settle);
      signal?.removeEventListener("abort", onAbort);
      if (error) reject(error);
      else resolve(capture);
    };
    const onAbort = () => finish(new BackupError("Backup cancelado."));
    const typedError = () =>
      new BackupError("Backup parado: você digitou no terminal. Nada foi salvo.");

    const stop = io.onOutput((bytes) => {
      if (finished) return;
      lastData = now();
      if (settle !== null) {
        clearTimeout(settle);
        settle = null;
      }
      const result = capture.push(decoder.decode(bytes, { stream: true }));
      if (result.kind === "tooBig") {
        finish(new BackupError("Saída grande demais: nada foi salvo."));
      } else if (result.kind === "reply") {
        // Digitou agora: nem a resposta automática sai (não completa o que ele digitou).
        if (io.typed() !== typedBase) {
          finish(typedError());
          return;
        }
        io.send(result.text).catch(() =>
          finish(new BackupError("Falha ao falar com o equipamento.")),
        );
      } else if (result.kind === "done") {
        settle = setTimeout(() => finish(null), SETTLE_MS);
      }
    });

    const watch = setInterval(() => {
      if (io.typed() !== typedBase) {
        finish(typedError());
      } else if (now() - lastData > IDLE_MS) {
        finish(new BackupError("O equipamento parou de responder. Nada foi salvo."));
      } else if (now() - started > TOTAL_MS) {
        finish(new BackupError("O comando passou de 10 minutos. Nada foi salvo."));
      }
    }, 500);

    if (signal?.aborted) return onAbort();
    signal?.addEventListener("abort", onAbort);
    io.send(`${command}\r`).catch(() =>
      finish(new BackupError("Falha ao falar com o equipamento.")),
    );
  });
}

/**
 * Backup: manda `command` (só leitura), passa as páginas e devolve a configuração limpa. Não
 * grava nada.
 */
export async function runBackup(
  io: BackupIo,
  command: string,
  signal?: AbortSignal,
  now: () => number = Date.now,
): Promise<BackupResult> {
  // Defesa em profundidade: quem chama já confere, mas nada que não seja leitura sai daqui.
  if (!isBackupCommand(command, isReadOnlyCommand)) {
    throw new BackupError("Use um comando que só mostra a configuração (show, display ou export).");
  }
  const capture = await runPaged(io, command, signal, now);
  const content = capture.result();
  if (looksRefused(content)) {
    throw new BackupError(
      "O equipamento não mostrou a configuração (veja o terminal). Talvez falte permissão (enable) ou o comando seja outro.",
    );
  }
  return { content, complete: looksComplete(command, content) };
}

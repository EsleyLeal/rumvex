import type { IDisposable, ITerminalOptions } from "@xterm/xterm";

/**
 * Defesas do terminal contra saída maliciosa (threat model: "Sequências de escape
 * maliciosas"). A saída vem do shell e, a partir da Fase 2, de equipamentos remotos.
 */

/**
 * Opções do xterm que fecham superfície:
 * - `linkHandler`: nega tudo. Com `null` (o padrão), o xterm abriria o link após um
 *   `confirm()`. A proteção principal é engolir o OSC 8 (ver `hardenParser`); esta é a segunda.
 * - `logLevel: "off"`: nada da sessão vai para o console do webview.
 *
 * Nunca habilitar `windowOptions`: permitiria reports de título/tamanho que viram input.
 */
export const hardenedOptions: ITerminalOptions = {
  linkHandler: { activate: () => undefined },
  logLevel: "off",
};

/** OSCs ignorados: 8 = hyperlink; 52 = escrita no clipboard. */
export const BLOCKED_OSC = [8, 52] as const;

interface ParserLike {
  parser: {
    registerOscHandler: (ident: number, callback: (data: string) => boolean) => IDisposable;
  };
}

/**
 * Registra handlers que "consomem" os OSCs bloqueados. O xterm chama o último handler
 * registrado primeiro e para no primeiro que devolve `true`: o comportamento padrão
 * (criar link) nunca roda.
 */
export function hardenParser(term: ParserLike): IDisposable[] {
  return BLOCKED_OSC.map((ident) => term.parser.registerOscHandler(ident, () => true));
}

const MAX_NOTICE = 200;

/**
 * Texto seguro para avisos internos escritos no terminal (erros, "processo encerrado"):
 * troca caracteres de controle (ESC, BEL, C1…) por "?" e limita o tamanho, para que uma
 * mensagem vinda do backend/servidor não vire sequência de escape.
 */
export function safeNotice(text: string): string {
  // eslint-disable-next-line no-control-regex -- remover controles é o objetivo
  const clean = text.replace(/[\u0000-\u001f\u007f-\u009f]/g, "?");
  return clean.length > MAX_NOTICE ? `${clean.slice(0, MAX_NOTICE)}…` : clean;
}

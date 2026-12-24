/**
 * Respostas que o próprio xterm manda quando o equipamento pergunta algo ao terminal: posição do
 * cursor (`ESC[linha;colunaR`), tipo do terminal (`ESC[?1;2c`, `ESC[>0;276;0c`), estado
 * (`ESC[0n`) e foco (`ESC[I`/`ESC[O`). Não são o usuário digitando: o MikroTik, por exemplo,
 * pergunta a posição do cursor logo depois do login, e isso não pode cancelar o login automático.
 */
// eslint-disable-next-line no-control-regex -- reconhecer sequências de escape é o objetivo
const REPLY = /^(\x1b\[\??\d+(;\d+)*R|\x1b\[[?>][\d;]*c|\x1b\[\d+n|\x1b\[[IO])+$/;

export function isTerminalReply(data: string): boolean {
  return REPLY.test(data);
}

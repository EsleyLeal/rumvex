import type { SessionId } from "../../ipc/session";
import type { VendorId } from "./highlight/profiles";

/**
 * O que o dono de uma aba (shell local, SSH) pode fazer com o terminal dela. O terminal não
 * sabe qual protocolo está do outro lado: só escreve a saída e manda a entrada para a sessão
 * ligada com `attach`.
 */
export interface TerminalHandle {
  /** Tamanho atual em colunas × linhas. */
  size(): { cols: number; rows: number };
  /** Saída crua da sessão. */
  write(bytes: Uint8Array): void;
  /** Aviso interno em cinza (`[texto]`). O texto é limpo de sequências de escape. */
  notice(text: string): void;
  /** Liga a entrada (teclas, colagem) e o redimensionamento a essa sessão. */
  attach(id: SessionId): void;
  /** Desliga da sessão atual. O que for digitado depois é descartado ou guardado (ver `bufferInput`). */
  detach(): void;
  focus(): void;
  /**
   * Texto da linha onde está o cursor (ex.: "Password:"), sem espaços no fim, depois de a tela
   * mostrar tudo o que já chegou.
   */
  currentLine(): Promise<string>;
  /** Quantas vezes o usuário digitou ou colou algo: muda = ele está mexendo no terminal. */
  inputCount(): number;
  /**
   * Manda texto à sessão ligada, na mesma fila do teclado (ex.: o comando do backup). Não conta
   * como digitado pelo usuário. Sem sessão, não manda nada.
   */
  send(text: string): Promise<void>;
  /** Recebe uma cópia da saída crua da sessão; devolve a função que para de receber. */
  onOutput(listener: (bytes: Uint8Array) => void): () => void;
  /** Fabricante reconhecido pelo prompt (destaque de cores), ou `null`. */
  vendor(): VendorId | null;
}

/**
 * Liga um terminal recém-criado a uma sessão. Chamado uma vez por terminal; a função devolvida
 * é chamada antes de o terminal ser destruído (fechar aba) e deve encerrar a sessão.
 */
export type TerminalDriver = (terminal: TerminalHandle) => () => void;

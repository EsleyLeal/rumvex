import type { IBufferCell, IBufferLine, IDisposable, ILink, Terminal } from "@xterm/xterm";

import { findMacs } from "./macText";

export interface MacHoverCallbacks {
  /** Mouse entrou num MAC (posição na janela). */
  onHover: (mac: string, x: number, y: number) => void;
  /** Mouse saiu do MAC. */
  onLeave: () => void;
}

/**
 * Texto da linha e a coluna de cada caractere. Caractere largo (CJK, emoji) ocupa 2 colunas:
 * sem esse mapa, o realce do MAC ficaria deslocado depois dele.
 */
export function lineText(line: IBufferLine, cols: number): { text: string; columns: number[] } {
  let text = "";
  const columns: number[] = [];
  // Um objeto reaproveitado para todas as colunas (sem alocar por célula).
  let cell: IBufferCell | undefined;
  for (let x = 0; x < cols; x++) {
    cell = line.getCell(x, cell);
    if (!cell || cell.getWidth() === 0) continue; // segunda metade de caractere largo
    const chars = cell.getChars() || " ";
    for (let i = 0; i < chars.length; i++) columns.push(x + 1);
    text += chars;
  }
  return { text, columns };
}

/**
 * Reconhece MACs na tela e avisa quando o mouse passa por cima. **Não é link:** clicar não
 * faz nada, sem sublinhado e sem cursor de mão (o terminal nunca abre nada vindo da saída).
 */
export function registerMacHover(term: Terminal, callbacks: MacHoverCallbacks): IDisposable {
  return term.registerLinkProvider({
    provideLinks(y, callback) {
      const line = term.buffer.active.getLine(y - 1);
      if (!line) {
        callback(undefined);
        return;
      }
      const { text, columns } = lineText(line, term.cols);
      const links: ILink[] = [];
      for (const match of findMacs(text)) {
        const startX = columns[match.index];
        const endX = columns[match.index + match.text.length - 1];
        if (startX === undefined || endX === undefined) continue;
        links.push({
          range: { start: { x: startX, y }, end: { x: endX, y } },
          text: match.text,
          decorations: { pointerCursor: false, underline: false },
          activate: () => undefined,
          hover: (event) => callbacks.onHover(match.text, event.clientX, event.clientY),
          leave: () => callbacks.onLeave(),
        });
      }
      callback(links.length > 0 ? links : undefined);
    },
  });
}

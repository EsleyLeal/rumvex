import type { IDisposable, ILink, Terminal } from "@xterm/xterm";

import { lineText } from "./macHover";
import { asnInfo, findAsns } from "./numberInfo";

export interface AsHoverCallbacks {
  onHover: (asn: number, x: number, y: number) => void;
  onLeave: () => void;
}

/**
 * AS especial (privado, documentação, reservado) ao passar o mouse. **Não é link:** clicar não
 * faz nada. AS público comum não ganha balão (não mostramos dono de AS).
 */
export function registerAsHover(term: Terminal, callbacks: AsHoverCallbacks): IDisposable {
  return term.registerLinkProvider({
    provideLinks(y, callback) {
      const line = term.buffer.active.getLine(y - 1);
      if (!line) {
        callback(undefined);
        return;
      }
      const { text, columns } = lineText(line, term.cols);
      const links: ILink[] = [];
      for (const match of findAsns(text)) {
        if (!asnInfo(match.asn)) continue;
        const startX = columns[match.index];
        const endX = columns[match.index + match.text.length - 1];
        if (startX === undefined || endX === undefined) continue;
        links.push({
          range: { start: { x: startX, y }, end: { x: endX, y } },
          text: match.text,
          decorations: { pointerCursor: false, underline: false },
          activate: () => undefined,
          hover: (event) => callbacks.onHover(match.asn, event.clientX, event.clientY),
          leave: () => callbacks.onLeave(),
        });
      }
      callback(links.length > 0 ? links : undefined);
    },
  });
}

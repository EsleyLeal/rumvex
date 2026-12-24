import type { IDisposable, ILink, Terminal } from "@xterm/xterm";

import { findIpv4 } from "./ipText";
import { lineText } from "./macHover";

export interface IpHoverCallbacks {
  /**
   * Como tratar o IP: `saved` (sessão salva: sublinhado, balão e duplo clique), `info` (faixa
   * especial: só o balão) ou `null` (nada).
   */
  kind: (ip: string) => "saved" | "info" | null;
  /** Mouse entrou no IP (posição na janela). */
  onHover: (ip: string, x: number, y: number) => void;
  /** Mouse saiu do IP. */
  onLeave: () => void;
  /** Clique em cima do IP (o duplo clique só abre se os cliques foram no próprio IP). */
  onClick: (ip: string) => void;
}

/**
 * Reconhece IPs de sessões salvas e de faixas especiais (privado, CGNAT…) na tela. Clique simples não faz nada (quem abre é o duplo
 * clique, tratado pela tela, e só para sessão salva pelo usuário).
 */
export function registerIpHover(term: Terminal, callbacks: IpHoverCallbacks): IDisposable {
  return term.registerLinkProvider({
    provideLinks(y, callback) {
      const line = term.buffer.active.getLine(y - 1);
      if (!line) {
        callback(undefined);
        return;
      }
      const { text, columns } = lineText(line, term.cols);
      const links: ILink[] = [];
      for (const match of findIpv4(text)) {
        const kind = callbacks.kind(match.text);
        if (!kind) continue;
        const saved = kind === "saved";
        const startX = columns[match.index];
        const endX = columns[match.index + match.text.length - 1];
        if (startX === undefined || endX === undefined) continue;
        links.push({
          range: { start: { x: startX, y }, end: { x: endX, y } },
          text: match.text,
          decorations: { pointerCursor: saved, underline: saved },
          activate: () => {
            if (saved) callbacks.onClick(match.text);
          },
          hover: (event) => callbacks.onHover(match.text, event.clientX, event.clientY),
          leave: () => callbacks.onLeave(),
        });
      }
      callback(links.length > 0 ? links : undefined);
    },
  });
}

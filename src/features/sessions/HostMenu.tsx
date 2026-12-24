import { useRef } from "react";

import { useDismiss } from "../../app/useDismiss";

interface HostMenuProps {
  /** Posição do clique direito. */
  x: number;
  y: number;
  onOpen: () => void;
  onHistory: () => void;
  onClose: () => void;
}

/** Menu do clique direito num host da árvore. */
export function HostMenu({ x, y, onOpen, onHistory, onClose }: HostMenuProps) {
  const rootRef = useRef<HTMLDivElement>(null);
  useDismiss(true, rootRef, onClose);

  const choose = (action: () => void) => () => {
    onClose();
    action();
  };

  return (
    <div
      ref={rootRef}
      className="menu tab-menu"
      role="menu"
      // Não passa da borda da janela.
      style={{
        left: Math.min(x, window.innerWidth - 220),
        top: Math.min(y, window.innerHeight - 80),
      }}
    >
      <button type="button" role="menuitem" onClick={choose(onOpen)}>
        Conectar
      </button>
      <button type="button" role="menuitem" onClick={choose(onHistory)}>
        Histórico…
      </button>
    </div>
  );
}

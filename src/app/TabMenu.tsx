import { useCallback, useRef } from "react";

import { useDismiss } from "./useDismiss";

export type TabClose = "this" | "others" | "all";

interface TabMenuProps {
  /** Posição do clique direito. */
  x: number;
  y: number;
  total: number;
  /** Aba de equipamento (SSH/Telnet): mostra "Backup da configuração". */
  onBackup?: () => void;
  /** Aba de equipamento: abrir o mesmo equipamento numa janela nova (outro monitor). */
  onNewWindow?: () => void;
  /** Aba de equipamento salvo: histórico de sessão. */
  onHistory?: () => void;
  /** Aba de equipamento: copiar "IP — descrição" para a área de transferência. */
  onCopy?: () => void;
  onChoose: (what: TabClose) => void;
  onClose: () => void;
}

/** Menu do clique direito numa aba: backup (equipamento) e fechar esta, as outras ou todas. */
export function TabMenu({
  x,
  y,
  total,
  onBackup,
  onNewWindow,
  onHistory,
  onCopy,
  onChoose,
  onClose,
}: TabMenuProps) {
  const rootRef = useRef<HTMLDivElement>(null);
  const close = useCallback(() => onClose(), [onClose]);
  useDismiss(true, rootRef, close);

  const choose = (what: TabClose) => {
    onClose();
    onChoose(what);
  };

  return (
    <div
      ref={rootRef}
      className="menu tab-menu"
      role="menu"
      // Não passa da borda da janela.
      style={{ left: Math.min(x, window.innerWidth - 220), top: y }}
    >
      {onCopy && (
        <button
          type="button"
          role="menuitem"
          onClick={() => {
            onClose();
            onCopy();
          }}
        >
          Copiar IP + descrição
        </button>
      )}
      {onBackup && (
        <button
          type="button"
          role="menuitem"
          onClick={() => {
            onClose();
            onBackup();
          }}
        >
          Backup da configuração…
        </button>
      )}
      {onHistory && (
        <button
          type="button"
          role="menuitem"
          onClick={() => {
            onClose();
            onHistory();
          }}
        >
          Histórico…
        </button>
      )}
      {onNewWindow && (
        <button
          type="button"
          role="menuitem"
          onClick={() => {
            onClose();
            onNewWindow();
          }}
        >
          Abrir em nova janela
        </button>
      )}
      <button type="button" role="menuitem" onClick={() => choose("this")}>
        Fechar esta aba
      </button>
      <button type="button" role="menuitem" disabled={total < 2} onClick={() => choose("others")}>
        Fechar as outras abas
      </button>
      <button type="button" role="menuitem" onClick={() => choose("all")}>
        Fechar todas as abas ({total})
      </button>
    </div>
  );
}

import { useId, useRef, type KeyboardEvent, type ReactNode } from "react";

const FOCUSABLE =
  "button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled)";

/** Tab e Shift+Tab circulam dentro do diálogo: o foco não escapa para a aba de trás. */
function trapFocus(event: KeyboardEvent, dialog: HTMLElement | null) {
  if (!dialog) return;
  const items = Array.from(dialog.querySelectorAll<HTMLElement>(FOCUSABLE));
  const first = items[0];
  const last = items[items.length - 1];
  if (!first || !last) return;
  if (event.shiftKey && document.activeElement === first) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && document.activeElement === last) {
    event.preventDefault();
    first.focus();
  }
}

interface ModalProps {
  title: string;
  children: ReactNode;
  /** Esc (com o foco no diálogo) chama isto: normalmente "cancelar". */
  onCancel: () => void;
  /** `pane` = cobre só a aba; `window` = cobre o app inteiro. */
  scope?: "pane" | "window";
  /** Borda vermelha para avisos de segurança. */
  tone?: "normal" | "danger";
  /** `wide` = janela grande (Configurações). */
  size?: "normal" | "wide";
}

/**
 * Diálogo modal: título, conteúdo e Esc para cancelar. O Esc só vale com o foco dentro do
 * diálogo: um diálogo de outra aba (escondido) nunca é cancelado por engano.
 */
export function Modal({
  title,
  children,
  onCancel,
  scope = "pane",
  tone = "normal",
  size = "normal",
}: ModalProps) {
  const titleId = useId();
  const dialogRef = useRef<HTMLDivElement>(null);

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      event.stopPropagation();
      onCancel();
      return;
    }
    if (event.key === "Tab") {
      trapFocus(event, dialogRef.current);
      // Diálogo dentro de outro (ex.: Configurações): só o de cima prende o foco.
      event.stopPropagation();
    }
  };

  return (
    <div className={`overlay overlay-${scope}`}>
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        ref={dialogRef}
        className={`modal${tone === "danger" ? " danger" : ""}${size === "wide" ? " wide" : ""}`}
        onKeyDown={onKeyDown}
      >
        <h2 id={titleId}>{title}</h2>
        {children}
      </div>
    </div>
  );
}

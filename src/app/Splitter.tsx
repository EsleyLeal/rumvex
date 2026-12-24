import { useRef, useState, type KeyboardEvent, type PointerEvent } from "react";

/** Passo das setas do teclado (px). */
const KEY_STEP = 20;

interface SplitterProps {
  /** Elemento cuja largura é ajustada (a barra de sessões), para medir a borda esquerda. */
  panel: () => HTMLElement | null;
  onResize: (width: number) => void;
  /** Duplo clique: volta para a largura automática. */
  onReset: () => void;
}

/**
 * Borda arrastável da barra de sessões. Durante o arrasto só uma linha guia se move; a largura
 * é aplicada ao soltar. Assim o terminal (e o equipamento) recebe um único redimensionamento,
 * e não dezenas por segundo.
 */
export function Splitter({ panel, onResize, onReset }: SplitterProps) {
  const [guide, setGuide] = useState<number | null>(null);
  const start = useRef<number>(0);

  const panelLeft = () => panel()?.getBoundingClientRect().left ?? 0;

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    start.current = panelLeft();
    setGuide(event.clientX);
  };

  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    if (guide !== null) setGuide(event.clientX);
  };

  const finish = (event: PointerEvent<HTMLDivElement>) => {
    if (guide === null) return;
    setGuide(null);
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    onResize(event.clientX - start.current);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const width = panel()?.getBoundingClientRect().width;
    if (width === undefined) return;
    if (event.key === "ArrowLeft") onResize(width - KEY_STEP);
    else if (event.key === "ArrowRight") onResize(width + KEY_STEP);
    else return;
    event.preventDefault();
  };

  return (
    <>
      <div
        className={guide === null ? "splitter" : "splitter dragging"}
        role="separator"
        aria-orientation="vertical"
        aria-label="Largura da barra de sessões"
        title="Arraste para ajustar a largura. Duplo clique: automática."
        tabIndex={0}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={finish}
        onPointerCancel={() => setGuide(null)}
        onDoubleClick={onReset}
        onKeyDown={onKeyDown}
      />
      {guide !== null && <div className="splitter-guide" style={{ left: guide }} />}
    </>
  );
}

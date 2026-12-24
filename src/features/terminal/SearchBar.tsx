import { useEffect, useRef, useState, type KeyboardEvent } from "react";

/** Tamanho máximo do texto buscado (a busca é texto puro, nunca expressão regular). */
export const MAX_SEARCH = 200;

export interface SearchResults {
  /** Posição da ocorrência atual (0 = primeira); -1 = passou do limite de destaques. */
  index: number;
  count: number;
}

interface SearchBarProps {
  results: SearchResults | null;
  /** Busca `text`: `forward` = próxima; `false` = anterior. */
  onFind: (text: string, forward: boolean, caseSensitive: boolean) => void;
  onClose: () => void;
}

/** Texto da contagem: "3 de 12", "nada encontrado"... */
export function resultsLabel(text: string, results: SearchResults | null): string {
  // Sem resultado ainda (ou busca sem contagem): não afirma nada.
  if (!text || !results) return "";
  if (results.count === 0) return "nada encontrado";
  if (results.index < 0) return `mais de ${results.count}`;
  return `${results.index + 1} de ${results.count}`;
}

/** Barra de busca no canto do terminal (Ctrl+F). Enter = próxima, Shift+Enter = anterior. */
export function SearchBar({ results, onFind, onClose }: SearchBarProps) {
  const [text, setText] = useState("");
  const [caseSensitive, setCaseSensitive] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
    inputRef.current?.select();
  }, []);

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      onClose();
    } else if (event.key === "Enter") {
      event.preventDefault();
      onFind(text, !event.shiftKey, caseSensitive);
    } else if (event.key.toLowerCase() === "f" && event.ctrlKey) {
      // Ctrl+F de novo: seleciona o texto para digitar outro.
      event.preventDefault();
      inputRef.current?.select();
    }
  };

  return (
    <div className="terminal-search" role="search">
      <input
        ref={inputRef}
        type="text"
        value={text}
        maxLength={MAX_SEARCH}
        spellCheck={false}
        autoComplete="off"
        placeholder="Buscar no terminal"
        aria-label="Buscar no terminal"
        onChange={(event) => {
          setText(event.target.value);
          onFind(event.target.value, true, caseSensitive);
        }}
        onKeyDown={onKeyDown}
      />
      <span className="muted small terminal-search-count" aria-live="polite">
        {resultsLabel(text, results)}
      </span>
      <button
        type="button"
        className={caseSensitive ? "icon-button on" : "icon-button"}
        aria-pressed={caseSensitive}
        title="Diferenciar maiúsculas"
        onClick={() => {
          setCaseSensitive(!caseSensitive);
          onFind(text, true, !caseSensitive);
          inputRef.current?.focus();
        }}
      >
        Aa
      </button>
      <button
        type="button"
        className="icon-button"
        title="Anterior (Shift+Enter)"
        aria-label="Anterior"
        onClick={() => onFind(text, false, caseSensitive)}
      >
        ↑
      </button>
      <button
        type="button"
        className="icon-button"
        title="Próxima (Enter)"
        aria-label="Próxima"
        onClick={() => onFind(text, true, caseSensitive)}
      >
        ↓
      </button>
      <button
        type="button"
        className="icon-button"
        title="Fechar (Esc)"
        aria-label="Fechar busca"
        onClick={onClose}
      >
        ×
      </button>
    </div>
  );
}

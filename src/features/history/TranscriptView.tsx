import { memo, useDeferredValue, useEffect, useMemo, useRef, useState } from "react";

import { isCommandError } from "../../ipc/error";
import { readHistory, type HistorySession } from "../../ipc/history";
import {
  CHUNK_LINES,
  clock,
  findMatches,
  MAX_MATCHES,
  parsePage,
  period,
  type Match,
  type TranscriptLine,
} from "./transcript";

interface ChunkProps {
  lines: TranscriptLine[];
  showTime: boolean;
  /** Resultados neste bloco (`line` conta a partir dele). */
  matches: Match[];
  /** O resultado atual, se está neste bloco. */
  current: Match | null;
}

const NO_MATCHES: Match[] = [];

/** Um bloco de linhas. Tudo entra como texto: a saída do equipamento não é confiável. */
const Chunk = memo(function Chunk({ lines, showTime, matches, current }: ChunkProps) {
  const prefix = (line: TranscriptLine) => (showTime && line.at !== null ? clock(line.at) : "");
  // Altura estimada enquanto o bloco está fora da tela.
  const style = { containIntrinsicSize: `auto ${lines.length * 18}px` };
  if (matches.length === 0) {
    return (
      <pre className="transcript-chunk" style={style}>
        {lines.map((line) => `${prefix(line)}${line.text}\n`).join("")}
      </pre>
    );
  }
  return (
    <pre className="transcript-chunk" style={style}>
      {lines.map((line, index) => {
        const found = matches.filter((m) => m.line === index);
        let at = 0;
        return (
          <span key={index}>
            {prefix(line)}
            {found.map((match) => {
              const before = line.text.slice(at, match.start);
              at = match.end;
              return (
                <span key={match.start}>
                  {before}
                  <mark className={match === current ? "current" : undefined}>
                    {line.text.slice(match.start, match.end)}
                  </mark>
                </span>
              );
            })}
            {line.text.slice(at)}
            {"\n"}
          </span>
        );
      })}
    </pre>
  );
});

interface TranscriptViewProps {
  session: HistorySession;
  onBack: () => void;
}

/** Texto de uma sessão guardada: só leitura, com busca. */
export function TranscriptView({ session, onBack }: TranscriptViewProps) {
  const [lines, setLines] = useState<TranscriptLine[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [showTime, setShowTime] = useState(true);
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const textRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let alive = true;
    const load = async () => {
      let part: number | null = null;
      do {
        const page = await readHistory(session.id, part);
        if (!alive) return;
        const more = parsePage(page);
        setLines((current) => current.concat(more));
        part = page.next;
      } while (part !== null);
    };
    load()
      .catch((e: unknown) => {
        if (alive) setError(isCommandError(e) ? e.message : "não foi possível abrir o histórico");
      })
      .finally(() => {
        if (alive) setLoading(false);
      });
    return () => {
      alive = false;
    };
  }, [session.id]);

  // A busca numa sessão enorme não pode atrasar a digitação.
  const wanted = useDeferredValue(query);
  const matches = useMemo(() => findMatches(lines, wanted), [lines, wanted]);
  const current = matches[Math.min(index, matches.length - 1)] ?? null;

  const chunks = useMemo(() => {
    const byChunk = new Map<number, Match[]>();
    // O mesmo objeto do resultado, com a linha contada dentro do bloco.
    const local = new Map<Match, Match>();
    for (const match of matches) {
      const chunk = Math.floor(match.line / CHUNK_LINES);
      const inside = { ...match, line: match.line % CHUNK_LINES };
      local.set(match, inside);
      const list = byChunk.get(chunk);
      if (list) list.push(inside);
      else byChunk.set(chunk, [inside]);
    }
    const parts: TranscriptLine[][] = [];
    for (let at = 0; at < lines.length; at += CHUNK_LINES) {
      parts.push(lines.slice(at, at + CHUNK_LINES));
    }
    return { parts, byChunk, local };
  }, [lines, matches]);

  useEffect(() => {
    if (current)
      textRef.current?.querySelector("mark.current")?.scrollIntoView({ block: "center" });
  }, [current]);

  const step = (by: number) => {
    if (matches.length > 0) setIndex((index + by + matches.length) % matches.length);
  };

  return (
    <div className="history-view">
      <div className="history-toolbar">
        <button type="button" onClick={onBack}>
          ← Voltar
        </button>
        <span className="muted small">{period(session.startedAt, session.endedAt)}</span>
        <input
          type="text"
          autoFocus
          placeholder="Buscar nesta sessão"
          aria-label="Buscar nesta sessão"
          value={query}
          maxLength={200}
          spellCheck={false}
          autoComplete="off"
          onChange={(event) => {
            setQuery(event.target.value);
            setIndex(0);
          }}
          onKeyDown={(event) => {
            if (event.key !== "Enter") return;
            event.preventDefault();
            step(event.shiftKey ? -1 : 1);
          }}
        />
        <span className="muted small" role="status">
          {query === ""
            ? ""
            : matches.length === 0
              ? "nada encontrado"
              : `${index + 1} de ${matches.length}${matches.length === MAX_MATCHES ? "+" : ""}`}
        </span>
        <label className="small">
          <input
            type="checkbox"
            checked={showTime}
            onChange={(event) => setShowTime(event.target.checked)}
          />{" "}
          Horário
        </label>
      </div>
      {session.state === "interrupted" && (
        <p className="warning-text small">
          O Rumvex fechou no meio desta sessão: os últimos segundos podem faltar.
        </p>
      )}
      {error && <p className="error">{error}</p>}
      <div className="transcript" ref={textRef} tabIndex={0} aria-label="Texto da sessão">
        {chunks.parts.map((part, number) => {
          const found = chunks.byChunk.get(number) ?? NO_MATCHES;
          const here =
            current && Math.floor(current.line / CHUNK_LINES) === number
              ? (chunks.local.get(current) ?? null)
              : null;
          return (
            <Chunk key={number} lines={part} showTime={showTime} matches={found} current={here} />
          );
        })}
        {loading && <p className="muted small">Abrindo…</p>}
        {!loading && !error && lines.length === 0 && (
          <p className="muted small">Nada foi guardado nesta sessão.</p>
        )}
      </div>
    </div>
  );
}

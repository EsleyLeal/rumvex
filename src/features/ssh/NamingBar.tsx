import { useState, type FormEvent } from "react";

import { isCommandError } from "../../ipc/error";
import { resolveHostName, setHostDescription } from "../../ipc/hosts";
import type { NamingHint } from "./sshConnection";

interface NamingBarProps {
  hostId: number;
  hint: NamingHint;
  /** Nome novo, ou `null` se ficou como estava. */
  onDone: (name: string | null) => void;
}

/**
 * Faixa no canto do terminal para identificar o equipamento. Nunca pega o foco sozinha: quem
 * está digitando no equipamento não é interrompido.
 */
export function NamingBar({ hostId, hint, onDone }: NamingBarProps) {
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const run = (action: Promise<void>, result: string | null) => {
    setBusy(true);
    setError(null);
    action
      .then(() => onDone(result))
      .catch((e: unknown) => {
        setError(isCommandError(e) ? e.message : "erro inesperado");
        setBusy(false);
      });
  };

  if (hint.kind === "differs") {
    const { saved, detected } = hint;
    return (
      <div className="session-bar naming" role="status">
        <span>
          Salvo como <strong>{saved}</strong>, mas o equipamento diz <strong>{detected}</strong>.
        </span>
        <button
          type="button"
          className="primary"
          disabled={busy}
          onClick={() => run(resolveHostName(hostId, detected, true), detected)}
        >
          Atualizar
        </button>
        <button
          type="button"
          disabled={busy}
          onClick={() => run(resolveHostName(hostId, detected, false), null)}
        >
          Manter
        </button>
        {error && <span className="error small">{error}</span>}
      </div>
    );
  }

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const value = name.trim();
    if (value !== "" && !busy) run(setHostDescription(hostId, value), value);
  };
  return (
    <form className="session-bar naming" onSubmit={submit}>
      <label>
        Nome do cliente{" "}
        <input
          value={name}
          maxLength={128}
          spellCheck={false}
          autoComplete="off"
          onChange={(event) => setName(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Escape") onDone(null);
          }}
        />
      </label>
      <button type="submit" className="primary" disabled={busy || name.trim() === ""}>
        Salvar
      </button>
      {hint.suggestion !== null && (
        <button
          type="button"
          disabled={busy}
          title="Nome visto no terminal. Confira se é deste equipamento, e não de outro acessado a partir dele."
          onClick={() => {
            const { suggestion } = hint;
            if (suggestion !== null) run(setHostDescription(hostId, suggestion), suggestion);
          }}
        >
          Usar {hint.suggestion}
        </button>
      )}
      <button type="button" title="Agora não" aria-label="Agora não" onClick={() => onDone(null)}>
        ×
      </button>
      {error && <span className="error small">{error}</span>}
    </form>
  );
}

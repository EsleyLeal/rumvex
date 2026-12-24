import { useCallback, useEffect, useState } from "react";

import { isCommandError } from "../../ipc/error";
import {
  deleteAllHistory,
  deleteHistory,
  getHistory,
  setHistoryEnabled,
  type HistorySession,
  type HostHistory,
} from "../../ipc/history";
import { Modal } from "../../shared/Modal";
import { duration, period, size } from "./transcript";
import { TranscriptView } from "./TranscriptView";

const STATE_LABEL: Record<HistorySession["state"], string | null> = {
  open: "guardando agora",
  ended: null,
  interrupted: "interrompida",
};

const messageOf = (error: unknown) => (isCommandError(error) ? error.message : "erro inesperado");

interface HistoryPanelProps {
  hostId: number;
  /** Nome ou endereço, para o título. */
  label: string;
  onClose: () => void;
}

/** Histórico de um equipamento: ligar ou desligar, ler e apagar sessões guardadas. */
export function HistoryPanel({ hostId, label, onClose }: HistoryPanelProps) {
  const [history, setHistory] = useState<HostHistory | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [reading, setReading] = useState<HistorySession | null>(null);
  /** Esperando a confirmação de apagar: uma sessão ou todas. */
  const [deleting, setDeleting] = useState<number | "all" | null>(null);

  const load = useCallback(
    () =>
      getHistory(hostId)
        .then(setHistory)
        .catch((e: unknown) => setError(messageOf(e))),
    [hostId],
  );
  useEffect(() => {
    void load();
  }, [load]);

  const run = async (work: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await work();
    } catch (e: unknown) {
      setError(messageOf(e));
    }
    await load();
    setBusy(false);
    setDeleting(null);
  };

  const enabled = history?.enabled ?? false;
  const finished = history?.sessions.filter((s) => s.state !== "open").length ?? 0;

  return (
    <Modal
      title={`Histórico de ${label}`}
      onCancel={onClose}
      scope="window"
      size={reading ? "wide" : undefined}
    >
      {reading ? (
        <TranscriptView session={reading} onBack={() => setReading(null)} />
      ) : (
        <div className="form history-list">
          <label className="history-switch">
            <input
              type="checkbox"
              role="switch"
              autoFocus
              checked={enabled}
              disabled={history === null || busy}
              onChange={() => void run(() => setHistoryEnabled(hostId, !enabled))}
            />
            <span>Guardar histórico deste equipamento</span>
          </label>
          <p className="muted small">
            Guarda o que aparece no terminal, só neste computador e criptografado. Se uma senha
            aparecer na tela, ela fica no histórico. As sessões saem sozinhas depois de 30 dias.
          </p>
          {error && <p className="error">{error}</p>}
          <div className="history-sessions">
            {history?.sessions.length === 0 && (
              <p className="muted small">Nenhuma sessão guardada.</p>
            )}
            {history?.sessions.map((session) => (
              <div key={session.id} className="history-row">
                <button type="button" className="history-open" onClick={() => setReading(session)}>
                  <span>{period(session.startedAt, session.endedAt)}</span>
                  <span className="muted small">
                    {[
                      duration(session.startedAt, session.endedAt),
                      size(session.bytes),
                      STATE_LABEL[session.state],
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  </span>
                </button>
                {session.state !== "open" &&
                  (deleting === session.id ? (
                    <button
                      type="button"
                      className="danger"
                      disabled={busy}
                      onClick={() => void run(() => deleteHistory(session.id))}
                    >
                      Confirmar
                    </button>
                  ) : (
                    <button type="button" disabled={busy} onClick={() => setDeleting(session.id)}>
                      Apagar
                    </button>
                  ))}
              </div>
            ))}
          </div>
          <div className="actions">
            {finished > 1 &&
              (deleting === "all" ? (
                <button
                  type="button"
                  className="danger"
                  disabled={busy}
                  onClick={() => void run(() => deleteAllHistory(hostId))}
                >
                  Confirmar: apagar {finished}
                </button>
              ) : (
                <button type="button" disabled={busy} onClick={() => setDeleting("all")}>
                  Apagar todas
                </button>
              ))}
            <button type="button" className="primary" onClick={onClose}>
              Fechar
            </button>
          </div>
        </div>
      )}
    </Modal>
  );
}

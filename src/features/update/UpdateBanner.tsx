import { useState } from "react";

import { Modal } from "../../shared/Modal";
import { progressLabel, type UpdateState } from "./useUpdates";
import type { UpdateInfo } from "../../ipc/update";

interface UpdateBannerProps {
  state: UpdateState;
  dismissed: string | null;
  /** Abas abertas agora: as conexões caem quando o app fecha para instalar. */
  openTabs: number;
  onInstall: (info: UpdateInfo) => void;
  onDismiss: (version: string) => void;
}

/** Texto do aviso de que as abas vão fechar. */
export function closingWarning(openTabs: number): string {
  // A instalação encerra as sessões de todas as janelas (não só as abas desta).
  if (openTabs === 0)
    return "O Rumvex (com todas as janelas) vai fechar e abrir de novo já atualizado.";
  const abas =
    openTabs === 1 ? "1 aba aberta será encerrada" : `${openTabs} abas abertas serão encerradas`;
  return `${abas}, mais as de outras janelas do Rumvex: o app fecha para instalar e abre de novo já atualizado.`;
}

/** Faixa no topo quando há versão nova. Nada é instalado sem clicar em "Instalar agora". */
export function UpdateBanner({
  state,
  dismissed,
  openTabs,
  onInstall,
  onDismiss,
}: UpdateBannerProps) {
  const [confirming, setConfirming] = useState(false);
  const [showNotes, setShowNotes] = useState(false);

  if (state.kind !== "available" && state.kind !== "installing" && state.kind !== "failed") {
    return null;
  }
  const { info } = state;
  if (state.kind !== "installing" && dismissed === info.version) return null;

  return (
    <div
      className={state.kind === "available" ? "update-bar available" : "update-bar"}
      role="status"
    >
      {state.kind === "available" && (
        <>
          <span>
            <strong>Rumvex {info.version}</strong> disponível (você está na {info.currentVersion}
            ).
          </span>
          {info.notes && (
            <button type="button" onClick={() => setShowNotes(true)}>
              Ver novidades
            </button>
          )}
          <button type="button" className="primary" onClick={() => setConfirming(true)}>
            Instalar agora
          </button>
          <button type="button" onClick={() => onDismiss(info.version)}>
            Depois
          </button>
        </>
      )}
      {state.kind === "installing" && <span>{progressLabel(state.progress)}</span>}
      {state.kind === "failed" && (
        <>
          <span>Atualização: {state.message}.</span>
          <button type="button" onClick={() => onDismiss(info.version)}>
            Fechar
          </button>
        </>
      )}
      {showNotes && info.notes && (
        <Modal
          title={`Novidades da ${info.version}`}
          scope="window"
          onCancel={() => setShowNotes(false)}
        >
          <div className="form">
            <pre className="update-notes">{info.notes}</pre>
            <div className="actions">
              <button type="button" autoFocus onClick={() => setShowNotes(false)}>
                Fechar
              </button>
            </div>
          </div>
        </Modal>
      )}
      {confirming && (
        <Modal title="Instalar atualização" scope="window" onCancel={() => setConfirming(false)}>
          <div className="form">
            <p>{closingWarning(openTabs)}</p>
            <p className="muted small">
              Sessões salvas, pastas, logins do Cofre e backups continuam como estão. A assinatura
              da versão é conferida antes de instalar.
            </p>
            <div className="actions">
              <button type="button" onClick={() => setConfirming(false)}>
                Cancelar
              </button>
              <button
                type="button"
                className="primary"
                autoFocus
                onClick={() => {
                  setConfirming(false);
                  onInstall(info);
                }}
              >
                Instalar {info.version}
              </button>
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
}

import { useCallback, useEffect, useReducer, useRef } from "react";

import { Modal } from "../../shared/Modal";
import type { TerminalDriver, TerminalHandle } from "../terminal/handle";
import { TerminalView } from "../terminal/TerminalView";
import { initialSerialState, serialReducer } from "./serialConnection";
import { createSerialController, type SerialController } from "./serialController";

interface SerialTabProps {
  path: string;
  baud: number;
  active: boolean;
  onInfo: (info: { title: string }) => void;
  onClose: () => void;
}

/**
 * Uma aba de console serial. Texto puro, por cabo: não há rede, login nem histórico ligado a um
 * host. O equipamento pede usuário/senha, se houver, na própria linha.
 */
export function SerialTab({ path, baud, active, onInfo, onClose }: SerialTabProps) {
  const [state, dispatch] = useReducer(serialReducer, initialSerialState(path, baud));
  const controllerRef = useRef<SerialController | null>(null);

  // Lido uma vez pelo TerminalView: um controlador por terminal.
  const driver = useCallback<TerminalDriver>(
    (terminal: TerminalHandle) => {
      const controller = createSerialController({ path, baud, terminal, dispatch });
      controllerRef.current = controller;
      controller.start();
      return () => {
        controller.dispose();
        if (controllerRef.current === controller) controllerRef.current = null;
      };
    },
    [path, baud],
  );

  const title = `${path} · ${baud}`;
  const onInfoRef = useRef(onInfo);
  useEffect(() => {
    onInfoRef.current = onInfo;
  });
  useEffect(() => {
    onInfoRef.current({ title });
  }, [title]);

  const { phase } = state;
  const retry = () => controllerRef.current?.start();

  return (
    <div className={active ? "pane" : "pane hidden"}>
      <TerminalView
        driver={driver}
        bufferInput={false}
        active={active}
        takeFocus={phase.kind !== "failed"}
        highlight
      />

      {phase.kind === "ended" && (
        <div className="session-bar" role="status">
          <span className={phase.lost ? "warning-text" : "muted"}>
            {phase.lost ? "Cabo removido ou porta perdida." : "Sessão encerrada."}
          </span>
          <button type="button" className="primary" onClick={retry}>
            Reconectar
          </button>
          <button type="button" onClick={onClose}>
            Fechar aba
          </button>
        </div>
      )}

      {active && phase.kind === "failed" && (
        <Modal title={`Não foi possível abrir ${path}`} onCancel={onClose}>
          <div className="form">
            <p>{phase.error.message.charAt(0).toUpperCase() + phase.error.message.slice(1)}.</p>
            <p className="muted small">
              Confira se o cabo está ligado, se a porta é a certa e se nenhum outro programa (como o
              PuTTY) está usando essa porta.
            </p>
            <div className="actions">
              <button type="button" onClick={onClose}>
                Fechar aba
              </button>
              <button type="button" className="primary" autoFocus onClick={retry}>
                Tentar de novo
              </button>
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
}

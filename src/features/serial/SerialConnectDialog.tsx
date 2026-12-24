import { useCallback, useEffect, useState } from "react";

import { isCommandError } from "../../ipc/error";
import { listSerialPorts, type SerialPortInfo } from "../../ipc/serial";
import { Modal } from "../../shared/Modal";

/** Velocidade padrão em console de rede (bps). */
const DEFAULT_BAUD = 9600;
/** Velocidades comuns em console de rede (bps). */
const BAUD_PRESETS = [DEFAULT_BAUD, 19200, 38400, 57600, 115200];

interface SerialConnectDialogProps {
  onConnect: (path: string, baud: number) => void;
  onCancel: () => void;
}

/**
 * Escolhe a porta serial e a velocidade. Lista as portas do sistema (sem precisar do Gerenciador
 * de Dispositivos); também dá para digitar o caminho à mão.
 */
export function SerialConnectDialog({ onConnect, onCancel }: SerialConnectDialogProps) {
  const [ports, setPorts] = useState<SerialPortInfo[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [path, setPath] = useState("");
  const [baud, setBaud] = useState(DEFAULT_BAUD);

  const load = useCallback(() => {
    listSerialPorts().then(
      (found) => {
        setPorts(found);
        // Escolhe a primeira porta, se o usuário ainda não digitou nada.
        setPath((current) => current || found[0]?.name || "");
      },
      (e: unknown) => {
        setPorts([]);
        setError(isCommandError(e) ? e.message : "não foi possível listar as portas");
      },
    );
  }, []);

  // Busca inicial. O `setState` acontece só no callback assíncrono (não no corpo do efeito).
  useEffect(() => {
    load();
  }, [load]);

  const refresh = () => {
    setPorts(null);
    setError(null);
    load();
  };

  const trimmed = path.trim();
  const canConnect = trimmed.length > 0;

  const submit = () => {
    if (canConnect) onConnect(trimmed, baud);
  };

  return (
    <Modal title="Abrir console serial" onCancel={onCancel} scope="window">
      <div className="form">
        <p className="muted small">
          Conexão por cabo (texto puro): não usa rede. O equipamento pede usuário e senha, se
          houver, na própria linha.
        </p>

        <label className="field">
          <span>Porta</span>
          <div className="row">
            <select
              value={ports?.some((p) => p.name === trimmed) ? trimmed : ""}
              onChange={(event) => setPath(event.target.value)}
              disabled={ports === null || ports.length === 0}
            >
              {ports !== null && ports.length === 0 && <option value="">nenhuma porta</option>}
              {ports === null && <option value="">procurando…</option>}
              {ports?.map((p) => (
                <option key={p.name} value={p.name}>
                  {p.description ? `${p.name} — ${p.description}` : p.name}
                </option>
              ))}
            </select>
            <button type="button" onClick={refresh} title="Atualizar a lista de portas">
              Atualizar
            </button>
          </div>
        </label>

        <label className="field">
          <span>Ou digite o caminho</span>
          <input
            type="text"
            value={path}
            placeholder="COM3 ou /dev/ttyUSB0"
            spellCheck={false}
            autoCapitalize="off"
            onChange={(event) => setPath(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") submit();
            }}
          />
        </label>

        <label className="field">
          <span>Velocidade (bps)</span>
          <select value={baud} onChange={(event) => setBaud(Number(event.target.value))}>
            {BAUD_PRESETS.map((value) => (
              <option key={value} value={value}>
                {value}
                {value === DEFAULT_BAUD ? " (padrão)" : ""}
              </option>
            ))}
          </select>
        </label>

        {error && <p className="warning-text small">{error}</p>}

        <div className="actions">
          <button type="button" onClick={onCancel}>
            Cancelar
          </button>
          <button type="button" className="primary" disabled={!canConnect} onClick={submit}>
            Conectar
          </button>
        </div>
      </div>
    </Modal>
  );
}

import { useState } from "react";

import { Modal } from "../../shared/Modal";

interface HostKeyChangedDialogProps {
  /** Endereço como aparece na aba. */
  target: string;
  /** Nome salvo do equipamento antigo. */
  savedName: string | null;
  onRetry: () => void;
  /** Confirmou: conectar de novo mostrando a chave nova. */
  onReplace: () => void;
  onClose: () => void;
}

/**
 * Host key mudou: conexão bloqueada. "É outro equipamento" pede uma segunda confirmação e só
 * abre uma nova tentativa: o antigo só é esquecido quando a chave nova for aceita.
 */
export function HostKeyChangedDialog({
  target,
  savedName,
  onRetry,
  onReplace,
  onClose,
}: HostKeyChangedDialogProps) {
  const [confirming, setConfirming] = useState(false);

  if (confirming) {
    return (
      <Modal
        title={`${target} é mesmo outro equipamento?`}
        onCancel={() => setConfirming(false)}
        tone="danger"
      >
        <div className="form">
          <p>
            Confirme só se você sabe que o IP passou para outro cliente ou que o equipamento foi
            trocado. Se não sabe, pergunte antes: pode ser alguém interceptando a conexão.
          </p>
          <p className="muted small">
            O Rumvex pede o login e mostra a chave nova antes de enviar a senha. Se você aceitar a
            chave, ele esquece o nome e o login antigos e apaga o histórico de sessão guardado do
            equipamento antigo
            {savedName && (
              <>
                {" "}
                (<strong>{savedName}</strong> continua aparecendo na busca como nome anterior)
              </>
            )}
            .
          </p>
          <div className="actions">
            <button type="button" autoFocus onClick={() => setConfirming(false)}>
              Voltar
            </button>
            <button type="button" className="danger" onClick={onReplace}>
              Sim, é outro equipamento
            </button>
          </div>
        </div>
      </Modal>
    );
  }

  return (
    <Modal title="A chave do servidor mudou" onCancel={onClose} tone="danger">
      <div className="form">
        <p>
          A chave de <strong>{target}</strong>
          {savedName && <> ({savedName})</>} não é a mesma da última conexão. A conexão foi{" "}
          <strong>bloqueada</strong> e nenhuma senha foi enviada.
        </p>
        <p>
          Isso acontece quando o IP passou para outro cliente ou o equipamento foi trocado ou
          reinstalado, mas também pode ser um ataque (alguém no meio do caminho se passando pelo
          equipamento).
        </p>
        <div className="actions">
          <button type="button" autoFocus onClick={onClose}>
            Fechar aba
          </button>
          <button type="button" onClick={onRetry}>
            Tentar de novo
          </button>
          <button type="button" onClick={() => setConfirming(true)}>
            É outro equipamento…
          </button>
        </div>
      </div>
    </Modal>
  );
}

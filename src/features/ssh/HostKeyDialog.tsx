import { Modal } from "../../shared/Modal";
import type { HostKeyQuestion } from "./sshConnection";
import { formatTarget } from "./target";

interface HostKeyDialogProps {
  question: HostKeyQuestion;
  onAnswer: (accept: boolean) => void;
}

/**
 * Primeira conexão com o equipamento (TOFU, "confiar no primeiro uso") ou troca confirmada de
 * equipamento: mostra a impressão
 * digital da chave para conferir. O foco começa no Cancelar para um Enter distraído não
 * aceitar a chave.
 */
export function HostKeyDialog({ question, onAnswer }: HostKeyDialogProps) {
  return (
    <Modal title="Chave nova do servidor" onCancel={() => onAnswer(false)}>
      <div className="form">
        {question.previousFingerprint !== null && (
          <p className="warning">
            Esta chave vai <strong>substituir</strong> a que estava salva. Nada do equipamento
            antigo é apagado se você cancelar, e a conexão continua bloqueada.
          </p>
        )}
        <p>
          {question.previousFingerprint === null
            ? "É a primeira conexão com "
            : "Chave do novo equipamento em "}
          <strong>{formatTarget(question.address, question.port)}</strong>. Confira se a impressão
          digital (fingerprint) abaixo é a do equipamento antes de confiar.
        </p>
        <dl className="fingerprint">
          <dt>Algoritmo</dt>
          <dd>{question.algorithm}</dd>
          <dt>Fingerprint</dt>
          <dd className="mono">{question.fingerprint}</dd>
          {question.previousFingerprint !== null && (
            <>
              <dt>Anterior</dt>
              <dd className="mono">{question.previousFingerprint}</dd>
            </>
          )}
        </dl>
        <p className="muted small">
          Se confiar, a chave fica salva. Se ela mudar numa próxima conexão, o Rumvex bloqueia. A
          pergunta expira em 2 minutos.
        </p>
        <div className="actions">
          <button type="button" autoFocus onClick={() => onAnswer(false)}>
            Cancelar
          </button>
          <button type="button" className="primary" onClick={() => onAnswer(true)}>
            Confiar e conectar
          </button>
        </div>
      </div>
    </Modal>
  );
}

import { useCallback, useEffect, useReducer, useRef, useState } from "react";

import type { HistoryStatus } from "../../ipc/history";
import type { SessionsTree } from "../../ipc/hosts";
import { Modal } from "../../shared/Modal";
import { BackupGate } from "../backup/BackupPanel";
import type { TerminalDriver, TerminalHandle } from "../terminal/handle";
import { TerminalView } from "../terminal/TerminalView";
import { HostKeyChangedDialog } from "./HostKeyChangedDialog";
import { HostKeyDialog } from "./HostKeyDialog";
import { LoginDialog } from "./LoginDialog";
import { NamingBar } from "./NamingBar";
import { initialSshState, needsAttention, sshReducer } from "./sshConnection";
import { createSshController, type SshController } from "./sshController";
import { formatTarget, sshTitle } from "./target";

export interface SshTabInfo {
  title: string;
  legacy: boolean;
  attention: boolean;
  history: HistoryStatus;
}

interface SshTabProps {
  address: string;
  port?: number;
  active: boolean;
  tree: SessionsTree | null;
  /** Título e avisos para a barra de abas. */
  onInfo: (info: SshTabInfo) => void;
  /** Host, credencial ou nome salvos mudaram. */
  onSaved: () => void;
  onClose: () => void;
  /** Reabre esta aba por Telnet. Só por clique: nunca cai sozinho para texto puro. */
  onOpenTelnet?: () => void;
  /** Muda a cada pedido de backup (menu da aba). */
  backupRequest?: number;
}

/** Texto com a primeira letra maiúscula (as mensagens do backend vêm em minúscula). */
const sentence = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

/** Uma aba SSH: terminal + login, host key e falhas da conexão. */
export function SshTab({
  address,
  port,
  active,
  tree,
  onInfo,
  onSaved,
  onClose,
  onOpenTelnet,
  backupRequest = 0,
}: SshTabProps) {
  const [state, dispatch] = useReducer(sshReducer, initialSshState(address, port));
  /** Terminal da aba, para a janela de backup. */
  const [terminal, setTerminal] = useState<TerminalHandle | null>(null);
  // Pedido de backup pelo menu da aba (ajuste durante a renderização, sem efeito).
  const [seenBackup, setSeenBackup] = useState(backupRequest);
  const [backupOpen, setBackupOpen] = useState(false);
  if (backupRequest !== seenBackup) {
    setSeenBackup(backupRequest);
    setBackupOpen(true);
  }

  const controllerRef = useRef<SshController | null>(null);
  const onSavedRef = useRef(onSaved);
  const onInfoRef = useRef(onInfo);
  useEffect(() => {
    onSavedRef.current = onSaved;
    onInfoRef.current = onInfo;
  });

  // Lido uma vez pelo TerminalView: um controlador por terminal.
  const driver = useCallback<TerminalDriver>(
    (terminal) => {
      setTerminal(terminal);
      const controller = createSshController({
        address,
        port,
        terminal,
        dispatch,
        onSaved: () => onSavedRef.current(),
      });
      controllerRef.current = controller;
      controller.start();
      return () => {
        controller.dispose();
        if (controllerRef.current === controller) controllerRef.current = null;
      };
    },
    [address, port],
  );

  const title = sshTitle(state.address, state.port, state.description);
  const attention = needsAttention(state.phase);
  useEffect(() => {
    onInfoRef.current({ title, legacy: state.legacy, attention, history: state.history });
  }, [title, state.legacy, attention, state.history]);

  const { phase } = state;
  /** "É outro equipamento" em andamento: o login tem de ser digitado. */
  const [replacing, setReplacing] = useState(false);
  const target = formatTarget(state.address, state.port);
  const dialogOpen =
    phase.kind === "login" ||
    phase.kind === "failed" ||
    phase.kind === "cancelled" ||
    (phase.kind === "connecting" && (phase.hostKey !== null || !!phase.legacyAsk));
  const retry = (legacy?: boolean) => {
    setReplacing(false);
    controllerRef.current?.start({ legacy });
  };

  return (
    <div className={active ? "pane" : "pane hidden"}>
      <TerminalView
        driver={driver}
        bufferInput={false}
        active={active}
        takeFocus={!dialogOpen}
        highlight
        hostId={state.hostId}
      />

      {backupOpen && (
        <BackupGate
          terminal={terminal}
          hostId={state.hostId}
          connected={phase.kind === "connected"}
          target={target}
          onClose={() => {
            setBackupOpen(false);
            controllerRef.current?.focusTerminal();
          }}
        />
      )}

      {phase.kind === "ended" && (
        <div className="session-bar" role="status">
          <span className={phase.lost ? "warning-text" : "muted"}>
            {phase.lost ? "Conexão perdida." : "Sessão encerrada."}
          </span>
          <button type="button" className="primary" onClick={() => retry()}>
            Reconectar
          </button>
          <button type="button" onClick={onClose}>
            Fechar aba
          </button>
        </div>
      )}

      {phase.kind === "connected" && state.naming && state.hostId !== null && (
        <NamingBar
          key={state.naming.kind}
          hostId={state.hostId}
          hint={state.naming}
          onDone={(name) => {
            dispatch({ type: "namingDone", name });
            if (name !== null) onSaved();
            controllerRef.current?.focusTerminal();
          }}
        />
      )}

      {/* Diálogos só na aba visível: o foco vai para eles quando ela é ativada. */}
      {active && phase.kind === "login" && (
        <LoginDialog
          target={target}
          initialUsername={state.username}
          initialKeyPath={state.keyPath}
          error={phase.error}
          hostCredential={state.credential}
          tree={tree}
          onSubmit={(login) => controllerRef.current?.submitLogin(login)}
          credentials={replacing ? [] : (tree?.credentials ?? [])}
          groups={tree?.credentialGroups ?? []}
          onUseCredential={
            replacing ? undefined : (saved) => controllerRef.current?.useCredential(saved)
          }
          onCancel={() => controllerRef.current?.cancelLogin()}
        />
      )}

      {active && phase.kind === "connecting" && phase.hostKey && (
        <HostKeyDialog
          key={phase.hostKey.promptId}
          question={phase.hostKey}
          onAnswer={(accept) =>
            phase.hostKey && controllerRef.current?.answerHostKey(phase.hostKey.promptId, accept)
          }
        />
      )}

      {active && phase.kind === "connecting" && phase.legacyAsk && (
        <Modal
          key={phase.legacyAsk.promptId}
          title={`${target} só aceita algoritmos antigos`}
          tone={phase.legacyAsk.known ? "danger" : "normal"}
          onCancel={() =>
            phase.legacyAsk && controllerRef.current?.answerHostKey(phase.legacyAsk.promptId, false)
          }
        >
          <div className="form">
            <p>
              O equipamento não aceita os algoritmos atuais (falhou em: {phase.legacyAsk.kind}).
              Conectar com os algoritmos legados?
            </p>
            {phase.legacyAsk.known && (
              <p className="error">
                Atenção: este equipamento já conectou antes com algoritmos modernos. Se ninguém
                trocou ou rebaixou o equipamento, isso pode indicar interceptação na rede. Na
                dúvida, cancele e confirme com quem cuida dele.
              </p>
            )}
            <p className="warning">
              São algoritmos antigos e fracos (ex.: SHA-1, diffie-hellman-group1). Use só em
              equipamento que não dá para atualizar. A opção fica salva neste host, e o login que
              você já informou é usado sem pedir de novo.
            </p>
            <div className="actions">
              <button
                type="button"
                autoFocus
                onClick={() =>
                  phase.legacyAsk &&
                  controllerRef.current?.answerHostKey(phase.legacyAsk.promptId, false)
                }
              >
                Cancelar
              </button>
              <button
                type="button"
                className="primary"
                onClick={() =>
                  phase.legacyAsk &&
                  controllerRef.current?.answerHostKey(phase.legacyAsk.promptId, true)
                }
              >
                Conectar com legados
              </button>
            </div>
          </div>
        </Modal>
      )}

      {active && phase.kind === "cancelled" && (
        <Modal title={`Conexão com ${target} cancelada`} onCancel={onClose}>
          <div className="actions">
            <button type="button" onClick={onClose}>
              Fechar aba
            </button>
            <button type="button" className="primary" autoFocus onClick={() => retry()}>
              Conectar
            </button>
          </div>
        </Modal>
      )}

      {active && phase.kind === "failed" && phase.blocked && (
        <HostKeyChangedDialog
          target={target}
          savedName={state.description}
          onRetry={() => retry()}
          onReplace={() => {
            // Outro equipamento: o backend exige login digitado (sem login salvo na lista).
            setReplacing(true);
            controllerRef.current?.start({ replace: true });
          }}
          onClose={onClose}
        />
      )}

      {active && phase.kind === "failed" && !phase.blocked && (
        <Modal title={`Não foi possível conectar a ${target}`} onCancel={onClose}>
          <div className="form">
            <p>{sentence(phase.error.message)}.</p>
            {phase.offerLegacy && (
              <p className="warning">
                O equipamento parece aceitar só algoritmos antigos e fracos (ex.: SHA-1,
                diffie-hellman-group1). Ligue os algoritmos legados só para equipamento que não dá
                para atualizar. A opção fica salva neste host.
              </p>
            )}
            {phase.error.kind === "refused" && onOpenTelnet && (
              <p className="muted small">
                O equipamento respondeu, mas não aceita SSH nesta porta. Talvez ele use Telnet
                (texto puro: a senha passa sem criptografia).
              </p>
            )}
            <div className="actions">
              <button type="button" onClick={onClose}>
                Fechar aba
              </button>
              {phase.error.kind === "refused" && onOpenTelnet && (
                <button type="button" onClick={onOpenTelnet}>
                  Abrir por Telnet
                </button>
              )}
              {phase.offerLegacy && (
                <button type="button" onClick={() => retry(true)}>
                  Tentar com algoritmos legados
                </button>
              )}
              <button type="button" className="primary" autoFocus onClick={() => retry()}>
                Tentar de novo
              </button>
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
}

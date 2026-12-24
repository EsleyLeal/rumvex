import { useEffect, useRef, useState, type FormEvent } from "react";

import { isCommandError } from "../../ipc/error";
import { backupTimestamp, saveBackup, type BackupInfo } from "../../ipc/backup";
import { Modal } from "../../shared/Modal";
import type { TerminalHandle } from "../terminal/handle";
import { isReadOnlyCommand } from "../telnet/autoLogin";
import { BACKUP_COMMANDS, isBackupCommand, suggestCommand } from "./capture";
import { BackupError, runBackup } from "./runBackup";

const OTHER = "__outro";

/** Comando usado da última vez neste host (só o comando; nada sensível). */
const prefKey = (hostId: number) => `rumvex.backupCommand.${hostId}`;

function rememberedCommand(hostId: number): string | null {
  try {
    const value = localStorage.getItem(prefKey(hostId));
    return value && isBackupCommand(value, isReadOnlyCommand) ? value : null;
  } catch {
    return null;
  }
}

function rememberCommand(hostId: number, command: string) {
  try {
    localStorage.setItem(prefKey(hostId), command);
  } catch {
    // Sem armazenamento: pergunta de novo da próxima vez.
  }
}

type Phase =
  | { kind: "choose" }
  | { kind: "running"; command: string }
  | { kind: "saved"; info: BackupInfo; complete: boolean }
  | { kind: "failed"; message: string };

interface BackupPanelProps {
  terminal: TerminalHandle;
  /** Host salvo desta conexão: dá o IP e a descrição do nome do arquivo. */
  hostId: number;
  target: string;
  onClose: () => void;
}

/**
 * Backup da configuração do equipamento da aba: escolhe o comando, junta a saída (que continua
 * aparecendo no terminal) e grava em Documentos\Rumvex\Backups. Só comandos de leitura.
 */
export function BackupPanel({ terminal, hostId, target, onClose }: BackupPanelProps) {
  const [phase, setPhase] = useState<Phase>({ kind: "choose" });
  const [choice, setChoice] = useState<string>(BACKUP_COMMANDS[0].command);
  const [other, setOther] = useState("");
  const [error, setError] = useState<string | null>(null);
  const abort = useRef<AbortController | null>(null);

  // Sugestão: o comando da última vez neste host, ou o do fabricante reconhecido pelo prompt.
  useEffect(() => {
    let alive = true;
    const remembered = rememberedCommand(hostId);
    void terminal.currentLine().then((prompt) => {
      if (!alive) return;
      const command = remembered ?? suggestCommand(prompt, terminal.vendor());
      if (BACKUP_COMMANDS.some((c) => c.command === command)) setChoice(command);
      else {
        setChoice(OTHER);
        setOther(command);
      }
    });
    return () => {
      alive = false;
    };
  }, [hostId, terminal]);

  // Aba fechada no meio: para de juntar.
  useEffect(() => () => abort.current?.abort(), []);

  const start = (event: FormEvent) => {
    event.preventDefault();
    const command = (choice === OTHER ? other : choice).trim();
    if (!isBackupCommand(command, isReadOnlyCommand)) {
      setError("Use um comando que só mostra a configuração (show, display ou export).");
      return;
    }
    setError(null);
    rememberCommand(hostId, command);
    const controller = new AbortController();
    abort.current = controller;
    setPhase({ kind: "running", command });
    terminal.focus();
    const io = {
      currentLine: () => terminal.currentLine(),
      send: (text: string) => terminal.send(text),
      onOutput: (listener: (bytes: Uint8Array) => void) => terminal.onOutput(listener),
      typed: () => terminal.inputCount(),
    };
    runBackup(io, command, controller.signal)
      .then(async ({ content, complete }) => {
        const info = await saveBackup(hostId, content, backupTimestamp(new Date()));
        setPhase({ kind: "saved", info, complete });
      })
      .catch((e: unknown) => {
        if (controller.signal.aborted && !(e instanceof BackupError)) return;
        const message =
          e instanceof BackupError
            ? e.message
            : isCommandError(e)
              ? `Não foi possível salvar: ${e.message}.`
              : "Erro inesperado no backup.";
        setPhase({ kind: "failed", message });
      });
  };

  if (phase.kind === "running") {
    return (
      <div className="session-bar backup-bar" role="status">
        <span>Fazendo backup com “{phase.command}”… não digite no terminal até terminar.</span>
        <button type="button" onClick={() => abort.current?.abort()}>
          Cancelar
        </button>
      </div>
    );
  }

  if (phase.kind === "saved") {
    return (
      <Modal title="Backup salvo" onCancel={onClose}>
        <div className="form">
          <div className="form-message">
            <p>
              Em <strong>Documentos\Rumvex\Backups\{phase.info.folder}</strong>, no arquivo{" "}
              <strong>{phase.info.fileName}</strong>.
            </p>
            {!phase.complete && (
              <p className="warning-text small">
                A saída não terminou como de costume (“end” ou “return”): confira se o arquivo está
                completo.
              </p>
            )}
            {phase.info.synced && (
              <p className="warning-text small">
                A pasta Documentos deste computador é sincronizada com o OneDrive: o arquivo vai
                para a nuvem. Se a política da empresa não permitir, mova o backup.
              </p>
            )}
            <p className="muted small">
              O arquivo tem a configuração completa, com hashes de senha, communities SNMP e chaves.
              Guarde com cuidado e não mande por e-mail ou chat.
            </p>
          </div>
          <div className="actions">
            <button type="button" className="primary" autoFocus onClick={onClose}>
              Entendi
            </button>
          </div>
        </div>
      </Modal>
    );
  }

  if (phase.kind === "failed") {
    return (
      <Modal title="Backup não concluído" onCancel={onClose}>
        <div className="form">
          <p>{phase.message}</p>
          <div className="actions">
            <button type="button" onClick={onClose}>
              Fechar
            </button>
            <button
              type="button"
              className="primary"
              autoFocus
              onClick={() => setPhase({ kind: "choose" })}
            >
              Tentar de novo
            </button>
          </div>
        </div>
      </Modal>
    );
  }

  return (
    <Modal title={`Backup de ${target}`} onCancel={onClose}>
      <form className="form" onSubmit={start}>
        <div className="form-message">
          <p>
            O Rumvex manda o comando, passa as páginas sozinho e salva a saída em
            Documentos\Rumvex\Backups, numa pasta com o IP e a descrição do equipamento.
          </p>
          <p className="muted small">
            O arquivo terá a configuração completa (hashes de senha, communities SNMP, chaves). Fica
            só neste computador.
          </p>
        </div>
        <label className="field">
          <span>Comando</span>
          <select value={choice} autoFocus onChange={(e) => setChoice(e.target.value)}>
            {BACKUP_COMMANDS.map((c) => (
              <option key={c.command} value={c.command}>
                {c.command} — {c.label}
              </option>
            ))}
            <option value={OTHER}>Outro…</option>
          </select>
        </label>
        {choice === OTHER && (
          <label className="field">
            <span>Comando (só leitura: show, display ou export)</span>
            <input
              type="text"
              value={other}
              maxLength={100}
              spellCheck={false}
              autoComplete="off"
              onChange={(e) => setOther(e.target.value)}
            />
          </label>
        )}
        {error && <p className="error">{error}</p>}
        <div className="actions">
          <button type="button" onClick={onClose}>
            Cancelar
          </button>
          <button type="submit" className="primary">
            Fazer backup
          </button>
        </div>
      </form>
    </Modal>
  );
}

interface BackupGateProps {
  terminal: TerminalHandle | null;
  hostId: number | null;
  connected: boolean;
  target: string;
  onClose: () => void;
}

/** Backup só com a sessão conectada e o host salvo (o nome do arquivo vem dele). */
export function BackupGate({ terminal, hostId, connected, target, onClose }: BackupGateProps) {
  if (connected && terminal && hostId !== null) {
    return <BackupPanel terminal={terminal} hostId={hostId} target={target} onClose={onClose} />;
  }
  return (
    <Modal title="Backup da configuração" onCancel={onClose}>
      <div className="form">
        <p>
          {connected
            ? "Esta conexão não está salva como host: não dá para nomear o backup."
            : "Conecte e entre no equipamento antes de fazer o backup."}
        </p>
        <div className="actions">
          <button type="button" className="primary" autoFocus onClick={onClose}>
            Entendi
          </button>
        </div>
      </div>
    </Modal>
  );
}

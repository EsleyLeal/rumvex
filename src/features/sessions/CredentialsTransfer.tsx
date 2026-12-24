import { useState, type FormEvent } from "react";

import { isCommandError } from "../../ipc/error";
import {
  exportCredentials,
  importCredentials,
  type CredentialInfo,
  type CredentialsExportInfo,
  type CredentialsImportInfo,
} from "../../ipc/hosts";
import { Modal } from "../../shared/Modal";
import { VAULT_NAME } from "../../shared/platform";

/** Mínimo da senha do arquivo (o backend confere de novo). */
export const MIN_FILE_PASSWORD = 12;

const messageOf = (e: unknown) => (isCommandError(e) ? e.message : "erro inesperado");

/** Confere a senha do arquivo antes de mandar: devolve o problema, ou `null`. */
export function filePasswordProblem(password: string, confirm: string): string | null {
  if ([...password].length < MIN_FILE_PASSWORD) {
    return `A senha do arquivo precisa de pelo menos ${MIN_FILE_PASSWORD} caracteres.`;
  }
  if (password !== confirm) return "As duas senhas do arquivo não são iguais.";
  return null;
}

interface ExportProps {
  credentials: CredentialInfo[];
  onDone: (info: CredentialsExportInfo) => void;
  onCancel: () => void;
}

/** Escolhe as credenciais e a senha do arquivo. As senhas saem do cofre só cifradas. */
export function ExportCredentialsModal({ credentials: all, onDone, onCancel }: ExportProps) {
  // Login por chave não vai: o arquivo da chave só existe neste computador.
  const credentials = all.filter((c) => c.keyPath === null);
  const [chosen, setChosen] = useState<Set<number>>(() => new Set());
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const personal = credentials.some((c) => chosen.has(c.id) && !c.telnet);

  const toggle = (id: number) => {
    const next = new Set(chosen);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    setChosen(next);
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    if (chosen.size === 0) {
      setError("Marque pelo menos uma credencial.");
      return;
    }
    const problem = filePasswordProblem(password, confirm);
    if (problem) {
      setError(problem);
      return;
    }
    setBusy(true);
    setError(null);
    exportCredentials([...chosen], password)
      .then(onDone)
      .catch((e: unknown) => {
        setError(messageOf(e));
        setBusy(false);
      });
  };

  return (
    <Modal title="Exportar credenciais" onCancel={onCancel} scope="window">
      <form onSubmit={submit} className="form">
        <div className="form-message">
          <p>
            Marque as credenciais para levar a outro computador. O arquivo leva as senhas,
            criptografadas com a <strong>senha do arquivo</strong>: passe essa senha à pessoa
            falando, nunca junto com o arquivo.
          </p>
        </div>
        <fieldset className="check-list">
          <legend className="muted small">Credenciais</legend>
          {credentials.map((c) => (
            <label key={c.id} className="check-row">
              <input type="checkbox" checked={chosen.has(c.id)} onChange={() => toggle(c.id)} />
              <span>
                {c.name}
                {c.name !== c.username && <span className="muted"> ({c.username})</span>}
                {!c.telnet && <span className="warning-text small"> · login do SSH</span>}
              </span>
            </label>
          ))}
        </fieldset>
        {credentials.length < all.length && (
          <p className="muted small">
            Logins por chave SSH não entram: a chave é um arquivo deste computador.
          </p>
        )}
        <label className="field">
          <span>Senha do arquivo (mínimo {MIN_FILE_PASSWORD} caracteres)</span>
          <input
            type="password"
            value={password}
            maxLength={1024}
            autoComplete="new-password"
            onChange={(e) => setPassword(e.target.value)}
          />
        </label>
        <label className="field">
          <span>Repita a senha do arquivo</span>
          <input
            type="password"
            value={confirm}
            maxLength={1024}
            autoComplete="new-password"
            onChange={(e) => setConfirm(e.target.value)}
          />
        </label>
        {personal && (
          <p className="warning-text small">
            Marcou login do SSH: se for a sua senha pessoal da rede corporativa, a pessoa vai entrar
            nos equipamentos com o seu nome. Leve só logins feitos para ser compartilhados.
          </p>
        )}
        <p className="muted small">
          Use uma senha do arquivo que não usa em mais nada (ex.: 3 ou 4 palavras soltas).
        </p>
        {error && <p className="error">{error}</p>}
        <div className="actions">
          <button type="button" onClick={onCancel}>
            Cancelar
          </button>
          <button type="submit" className="primary" disabled={busy}>
            {busy ? "Gerando…" : `Exportar ${chosen.size || ""}`.trim()}
          </button>
        </div>
      </form>
    </Modal>
  );
}

interface ImportProps {
  fileName: string;
  data: Uint8Array;
  onDone: (info: CredentialsImportInfo) => void;
  onCancel: () => void;
}

/** Pede a senha do arquivo `.npcred` escolhido e importa. */
export function ImportCredentialsModal({ fileName, data, onDone, onCancel }: ImportProps) {
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (busy || password === "") return;
    setBusy(true);
    setError(null);
    importCredentials(data, password)
      .then(onDone)
      .catch((e: unknown) => {
        setError(messageOf(e));
        setBusy(false);
      });
  };

  return (
    <Modal title={`Importar ${fileName}`} onCancel={onCancel} scope="window">
      <form onSubmit={submit} className="form">
        <div className="form-message">
          <p>
            Digite a senha do arquivo que quem exportou passou para você. As senhas vão direto para
            o {VAULT_NAME}; credencial com nome que já existe aqui fica como está.
          </p>
        </div>
        <label className="field">
          <span>Senha do arquivo</span>
          <input
            type="password"
            value={password}
            autoFocus
            maxLength={1024}
            autoComplete="off"
            onChange={(e) => setPassword(e.target.value)}
          />
        </label>
        {error && <p className="error">{error}</p>}
        <div className="actions">
          <button type="button" onClick={onCancel}>
            Cancelar
          </button>
          <button type="submit" className="primary" disabled={busy || password === ""}>
            {busy ? "Importando…" : "Importar"}
          </button>
        </div>
      </form>
    </Modal>
  );
}

/** Texto do resultado da importação. */
export function importSummary(info: CredentialsImportInfo): string {
  const parts: string[] = [];
  if (info.created.length > 0) parts.push(`Importadas: ${info.created.join(", ")}.`);
  if (info.existing.length > 0) {
    parts.push(`Já existiam aqui (ficaram como estavam): ${info.existing.join(", ")}.`);
  }
  if (info.invalid.length > 0) parts.push(`Com problema no arquivo: ${info.invalid.join(", ")}.`);
  if (parts.length === 0) return "O arquivo não tinha credenciais.";
  parts.push("Apague o arquivo .npcred deste computador: ele não é mais necessário.");
  return parts.join(" ");
}

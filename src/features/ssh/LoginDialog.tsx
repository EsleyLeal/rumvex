import { useEffect, useState, type FormEvent } from "react";

import type { CredentialGroupInfo, CredentialInfo, SessionsTree } from "../../ipc/hosts";
import { listSshKeyFiles, type LoginInput } from "../../ipc/ssh";
import { Modal } from "../../shared/Modal";
import { groupCredentials, NO_GROUP_NAME } from "../credentials/groups";
import { credentialForLogin } from "../sessions/tree";
import { IS_LINUX, VAULT_NAME } from "../../shared/platform";

const TYPED = "typed";
const KEY = "key";

/** Nome do arquivo, sem a pasta. */
const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

interface LoginDialogProps {
  /** `IP` ou `IP:porta`, para o título. */
  target: string;
  initialUsername: string;
  /** Arquivo da chave usado antes neste equipamento; `null` = login por senha. */
  initialKeyPath?: string | null;
  error: string | null;
  /** Credencial atual do host (sem senha). */
  hostCredential: CredentialInfo | null;
  /** Para avisar quantos hosts compartilham a credencial. */
  tree: SessionsTree | null;
  onSubmit: (login: LoginInput) => void;
  /** Logins salvos (com senha no cofre ou chave) para escolher em vez de digitar. */
  credentials?: CredentialInfo[];
  groups?: CredentialGroupInfo[];
  /** Escolheu um login salvo: a senha fica no cofre. */
  onUseCredential?: (credential: CredentialInfo) => void;
  onCancel: () => void;
}

/**
 * Pede usuário e senha, ou usuário e chave SSH (só o caminho; quem lê é o backend). A senha fica só no estado deste formulário e é apagada assim que é
 * enviada; nunca volta do backend.
 */
export function LoginDialog({
  target,
  initialUsername,
  initialKeyPath = null,
  error,
  hostCredential,
  tree,
  onSubmit,
  credentials = [],
  groups = [],
  onUseCredential,
  onCancel,
}: LoginDialogProps) {
  const saved = credentials.filter((c) => c.hasPassword || c.keyPath !== null);
  const sections = groupCredentials(saved, groups);
  const flat = sections.length === 1 && sections[0]?.name === NO_GROUP_NAME;
  const [choice, setChoice] = useState(initialKeyPath ? KEY : TYPED);
  const byKey = choice === KEY;
  const typed = byKey || choice === TYPED || !onUseCredential;
  const [keyFiles, setKeyFiles] = useState<string[]>([]);
  const [keyPath, setKeyPath] = useState(initialKeyPath ?? "");
  const [username, setUsername] = useState(initialUsername);
  const [password, setPassword] = useState("");
  const [save, setSave] = useState(false);
  const [localError, setLocalError] = useState<string | null>(null);

  const shared = byKey ? null : credentialForLogin(tree, hostCredential, username);

  // Chaves da pasta .ssh, só quando a pessoa escolhe entrar com chave.
  useEffect(() => {
    if (!byKey) return;
    let current = true;
    listSshKeyFiles().then(
      (files) => {
        if (!current) return;
        setKeyFiles(files);
        setKeyPath((path) => path || (files[0] ?? ""));
      },
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [byKey]);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!typed) {
      const chosen = saved.find((c) => String(c.id) === choice);
      if (chosen) onUseCredential?.(chosen);
      return;
    }
    const user = username.trim();
    if (user === "") {
      setLocalError("Informe o usuário.");
      return;
    }
    if (byKey) {
      if (keyPath.trim() === "") {
        setLocalError("Informe o arquivo da chave.");
        return;
      }
      onSubmit({ username: user, password, save, keyPath: keyPath.trim() });
      setPassword("");
      return;
    }
    if (password === "") {
      setLocalError("Informe a senha.");
      return;
    }
    onSubmit({ username: user, password, save });
    setPassword("");
  };

  return (
    <Modal title={`Login em ${target}`} onCancel={onCancel}>
      <form onSubmit={submit} className="form">
        <label className="field">
          <span>Login</span>
          <select
            value={choice}
            onChange={(e) => {
              setChoice(e.target.value);
              setPassword("");
              setSave(false);
              setLocalError(null);
            }}
          >
            <option value={TYPED}>Digitar usuário e senha</option>
            <option value={KEY}>Usar chave SSH</option>
            {onUseCredential &&
              (flat
                ? sections[0]?.credentials.map((c) => (
                    <option key={c.id} value={String(c.id)}>
                      {c.name} ({c.username})
                    </option>
                  ))
                : sections.map((section) => (
                    <optgroup key={section.id ?? "sem-grupo"} label={section.name}>
                      {section.credentials.map((c) => (
                        <option key={c.id} value={String(c.id)}>
                          {c.name} ({c.username})
                        </option>
                      ))}
                    </optgroup>
                  )))}
          </select>
        </label>
        {!typed && (
          <p className="muted small">
            A senha ou a chave é a que está salva. Se conectar, este login fica lembrado neste
            equipamento e nas próximas vezes o Rumvex entra sozinho.
          </p>
        )}
        {typed && (
          <>
            <label className="field">
              <span>Usuário</span>
              <input
                value={username}
                maxLength={255}
                autoFocus={initialUsername === ""}
                autoComplete="off"
                spellCheck={false}
                onChange={(e) => setUsername(e.target.value)}
              />
            </label>
            {byKey && (
              <label className="field">
                <span>Arquivo da chave privada</span>
                <input
                  value={keyPath}
                  maxLength={1024}
                  list="ssh-key-files"
                  placeholder={IS_LINUX ? "/home/voce/.ssh/id_ed25519" : "C:\\chaves\\id_ed25519"}
                  autoComplete="off"
                  spellCheck={false}
                  onChange={(e) => {
                    setKeyPath(e.target.value);
                    setLocalError(null);
                  }}
                />
                <datalist id="ssh-key-files">
                  {keyFiles.map((path) => (
                    <option key={path} value={path}>
                      {fileName(path)}
                    </option>
                  ))}
                </datalist>
              </label>
            )}
            <label className="field">
              <span>{byKey ? "Senha da chave (se tiver)" : "Senha"}</span>
              <input
                type="password"
                value={password}
                maxLength={1024}
                autoFocus={initialUsername !== ""}
                autoComplete="off"
                onChange={(e) => {
                  setPassword(e.target.value);
                  setLocalError(null);
                }}
              />
            </label>
            <label className="check">
              <input type="checkbox" checked={save} onChange={(e) => setSave(e.target.checked)} />
              <span>
                Salvar senha {byKey ? "da chave " : ""}no {VAULT_NAME}
              </span>
            </label>
            {byKey && (
              <p className="muted small">
                O Rumvex guarda só o caminho do arquivo, nunca a chave.
              </p>
            )}
            {save && !byKey && (
              <p className={shared && shared.hostCount > 1 ? "warning" : "muted small"}>
                {shared
                  ? `A senha passa a valer para a credencial “${shared.credential.name}”, ` +
                    `usada por ${shared.hostCount} ${shared.hostCount === 1 ? "host" : "hosts"}. ` +
                    "Se ela já tinha senha salva, a senha antiga é trocada em todos eles." +
                    (shared.sameUsername > 1
                      ? ` Há ${shared.sameUsername} credenciais com este usuário; vale a usada por último.`
                      : "")
                  : `A senha fica no ${VAULT_NAME}, nunca no banco do Rumvex.`}
              </p>
            )}
          </>
        )}
        {(localError ?? error) && <p className="error">{localError ?? error}</p>}
        <div className="actions">
          <button type="button" onClick={onCancel}>
            Cancelar
          </button>
          <button type="submit" className="primary">
            Conectar
          </button>
        </div>
      </form>
    </Modal>
  );
}

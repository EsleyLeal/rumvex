import { useState, type FormEvent } from "react";

import { isCommandError } from "../../ipc/error";
import { createCredential, type CredentialGroupInfo, type CredentialInfo } from "../../ipc/hosts";
import { Modal } from "../../shared/Modal";
import { groupCredentials, NO_GROUP_NAME } from "../credentials/groups";
import { newLoginFields, newLoginRequest } from "../sessions/NewLoginModal";
import { VAULT_NAME } from "../../shared/platform";

/** Por que a janela abriu. */
export type LoginAsk = { reason: "new" } | { reason: "refused"; name: string };

const NEW = "new";

interface TelnetLoginModalProps {
  ask: LoginAsk;
  target: string;
  /** Logins liberados para o Telnet. */
  credentials: CredentialInfo[];
  groups: CredentialGroupInfo[];
  /** Login escolhido ou criado: a aba liga ao host e entra com ele. */
  onChosen: (credential: CredentialInfo) => void;
  /** "Digitar no terminal": nada é salvo nem digitado. */
  onCancel: () => void;
}

/**
 * O equipamento pediu login e o host ainda não tem um (ou o salvo foi recusado). O login escolhido
 * fica lembrado neste host: nas próximas conexões o Rumvex entra sozinho.
 */
export function TelnetLoginModal({
  ask,
  target,
  credentials,
  groups,
  onChosen,
  onCancel,
}: TelnetLoginModalProps) {
  const sections = groupCredentials(credentials, groups);
  // Só "Sem grupo" e nenhum grupo criado: lista simples, sem cabeçalho.
  const flat = sections.length === 1 && sections[0]?.name === NO_GROUP_NAME;
  const [choice, setChoice] = useState(NEW);
  const [values, setValues] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    if (choice !== NEW) {
      const chosen = credentials.find((c) => String(c.id) === choice);
      if (chosen) onChosen(chosen);
      return;
    }
    setBusy(true);
    setError(null);
    createCredential(newLoginRequest(values))
      .then(onChosen)
      .catch((e: unknown) => {
        setError(isCommandError(e) ? e.message : "erro inesperado");
        setBusy(false);
      });
  };

  return (
    <Modal title={`Login em ${target}`} onCancel={onCancel}>
      <form onSubmit={submit} className="form">
        <div className="form-message">
          {ask.reason === "refused" ? (
            <p>O equipamento recusou o login “{ask.name}”. Escolha outro ou cadastre um novo.</p>
          ) : (
            <p>
              O equipamento pediu login. Escolha um login salvo ou cadastre um novo: nas próximas
              vezes o Rumvex entra sozinho neste equipamento.
            </p>
          )}
          <p className="muted small">
            Telnet não é criptografado: usuário e senha passam legíveis pela rede. As senhas ficam
            no {VAULT_NAME}. Em servidor de terceiros (ex.: route servers públicos), nunca use login
            da empresa.
          </p>
        </div>

        <label className="field">
          <span>Login</span>
          <select value={choice} autoFocus onChange={(e) => setChoice(e.target.value)}>
            <option value={NEW}>Novo login…</option>
            {flat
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
                ))}
          </select>
        </label>

        {choice === NEW &&
          newLoginFields(groups).map((field) => (
            <label key={field.name} className="field">
              <span>{field.label}</span>
              {field.type === "select" ? (
                <select
                  value={values[field.name] ?? field.initial}
                  onChange={(e) => setValues({ ...values, [field.name]: e.target.value })}
                >
                  {field.options.map((o) => (
                    <option key={o.value} value={o.value}>
                      {o.label}
                    </option>
                  ))}
                </select>
              ) : (
                <input
                  type={field.type === "password" ? "password" : "text"}
                  value={values[field.name] ?? ""}
                  maxLength={field.type === "text" ? (field.maxLength ?? 255) : 1024}
                  spellCheck={false}
                  autoComplete={field.type === "password" ? "new-password" : "off"}
                  onChange={(e) => setValues({ ...values, [field.name]: e.target.value })}
                />
              )}
            </label>
          ))}

        {error && <p className="error">{error}</p>}
        <div className="actions">
          <button type="button" onClick={onCancel}>
            Digitar no terminal
          </button>
          <button type="submit" className="primary" disabled={busy}>
            Entrar
          </button>
        </div>
      </form>
    </Modal>
  );
}

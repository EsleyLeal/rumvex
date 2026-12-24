import { useState, type FormEvent, type ReactNode } from "react";

import { Modal } from "./Modal";

export type FormField =
  | { name: string; label: string; type: "text"; initial?: string; maxLength?: number }
  /** Senha: nunca pré-preenchida. */
  | { name: string; label: string; type: "password" }
  | {
      name: string;
      label: string;
      type: "select";
      initial: string;
      options: { value: string; label: string }[];
    };

interface FormModalProps {
  title: string;
  /** Texto acima dos campos (ex.: confirmação de algo destrutivo). */
  message?: ReactNode;
  fields?: FormField[];
  submitLabel: string;
  danger?: boolean;
  /** Ação em andamento: o botão de confirmar fica desligado (evita envio duplo). */
  busy?: boolean;
  /** Erro devolvido pelo backend na última tentativa. */
  error?: string | null;
  onSubmit: (values: Record<string, string>) => void;
  onCancel: () => void;
}

/** Diálogo genérico de confirmação ou de 1–2 campos (ações da árvore de sessões). */
export function FormModal({
  title,
  message,
  fields = [],
  submitLabel,
  danger = false,
  busy = false,
  error,
  onSubmit,
  onCancel,
}: FormModalProps) {
  const [values, setValues] = useState<Record<string, string>>(() =>
    Object.fromEntries(
      fields.map((field) => [field.name, field.type === "password" ? "" : (field.initial ?? "")]),
    ),
  );

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!busy) onSubmit(values);
  };

  return (
    <Modal title={title} onCancel={onCancel} scope="window" tone={danger ? "danger" : "normal"}>
      <form onSubmit={submit} className="form">
        {message && <div className="form-message">{message}</div>}
        {fields.map((field, index) => (
          <label key={field.name} className="field">
            <span>{field.label}</span>
            {field.type === "password" ? (
              <input
                type="password"
                value={values[field.name] ?? ""}
                maxLength={1024}
                autoFocus={index === 0}
                autoComplete="new-password"
                onChange={(e) => setValues({ ...values, [field.name]: e.target.value })}
              />
            ) : field.type === "text" ? (
              <input
                value={values[field.name] ?? ""}
                maxLength={field.maxLength ?? 255}
                autoFocus={index === 0}
                spellCheck={false}
                autoComplete="off"
                onChange={(e) => setValues({ ...values, [field.name]: e.target.value })}
              />
            ) : (
              <select
                value={values[field.name] ?? ""}
                autoFocus={index === 0}
                onChange={(e) => setValues({ ...values, [field.name]: e.target.value })}
              >
                {field.options.map((option) => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
            )}
          </label>
        ))}
        {error && <p className="error">{error}</p>}
        <div className="actions">
          {/* Sem campos (confirmação), o foco começa no Cancelar: Enter distraído não apaga nada. */}
          <button type="button" onClick={onCancel} autoFocus={fields.length === 0}>
            Cancelar
          </button>
          <button type="submit" className={danger ? "danger" : "primary"} disabled={busy}>
            {submitLabel}
          </button>
        </div>
      </form>
    </Modal>
  );
}

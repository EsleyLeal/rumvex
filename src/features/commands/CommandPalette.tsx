import { useState, type FormEvent } from "react";

import { Modal } from "../../shared/Modal";
import type { Identified } from "./identify";
import {
  buildCommand,
  fieldsFor,
  searchLibrary,
  STEP_LABELS,
  STEPS,
  VENDOR_LABELS,
  type CommandIntent,
  type LibraryVendor,
} from "./library";

interface CommandPaletteProps {
  /** Fabricante reconhecido na aba (`null` = o usuário escolhe). */
  detected: Identified | null;
  /** Escreve o comando na linha do terminal, **sem Enter**. */
  onInsert: (command: string, vendor: LibraryVendor) => void;
  onClose: () => void;
}

const VENDORS = Object.keys(VENDOR_LABELS) as LibraryVendor[];

/** PROTÓTIPO: busca "o que eu quero ver" e monta o comando do fabricante da aba. */
export function CommandPalette({ detected, onInsert, onClose }: CommandPaletteProps) {
  const [vendor, setVendor] = useState<LibraryVendor>(detected?.vendor ?? "cisco-ios");
  const [query, setQuery] = useState("");
  const [chosenId, setChosenId] = useState<string | null>(null);
  const [values, setValues] = useState<Record<string, string>>({});

  const results = searchLibrary(query, vendor).sort(
    (a, b) => STEPS.indexOf(a.step) - STEPS.indexOf(b.step),
  );
  const chosen: CommandIntent | undefined =
    results.find((intent) => intent.id === chosenId) ?? results[0];
  const fields = chosen ? fieldsFor(chosen, vendor) : [];
  const command = chosen ? buildCommand(chosen, vendor, values) : null;
  const entry = chosen?.commands[vendor];

  const insert = (event: FormEvent) => {
    event.preventDefault();
    if (command) onInsert(command, vendor);
  };

  return (
    <Modal title="Comandos" scope="pane" size="wide" onCancel={onClose}>
      <form className="form command-palette" onSubmit={insert}>
        <div className="command-palette-top">
          <input
            autoFocus
            value={query}
            placeholder="O que você quer ver? Ex.: bater gerência, sinal fibra, mac vlan, bgp"
            spellCheck={false}
            autoComplete="off"
            aria-label="Buscar comando"
            onChange={(e) => {
              setQuery(e.target.value);
              setChosenId(null);
            }}
          />
          <select
            value={vendor}
            aria-label="Fabricante"
            onChange={(e) => setVendor(e.target.value as LibraryVendor)}
          >
            {VENDORS.map((id) => (
              <option key={id} value={id}>
                {VENDOR_LABELS[id]}
                {detected?.sure && id === detected.vendor ? " (desta aba)" : ""}
              </option>
            ))}
          </select>
        </div>
        {!detected?.sure && (
          <p className="muted small">
            {detected?.remembered
              ? "Você escolheu este fabricante antes para este equipamento. Se estiver errado, troque na lista."
              : detected
                ? `Parece ${VENDOR_LABELS[detected.vendor]}, mas não dá para ter certeza pelo prompt: confira na lista ao lado.`
                : "Não reconheci o fabricante desta aba: escolha na lista ao lado."}
          </p>
        )}

        <div className="command-palette-body">
          <ul className="command-palette-list" role="listbox" aria-label="Resultados">
            {results.length === 0 && (
              <li className="muted">Nada encontrado para este fabricante.</li>
            )}
            {STEPS.map((step) => {
              const inStep = results.filter((intent) => intent.step === step);
              if (inStep.length === 0) return null;
              return [
                <li key={step} className="command-palette-step" role="presentation">
                  {STEP_LABELS[step]}
                </li>,
                ...inStep.map((intent) => (
                  <li key={intent.id}>
                    <button
                      type="button"
                      role="option"
                      aria-selected={intent.id === chosen?.id}
                      className={intent.id === chosen?.id ? "selected" : ""}
                      onClick={() => setChosenId(intent.id)}
                    >
                      {intent.title}
                    </button>
                  </li>
                )),
              ];
            })}
          </ul>

          {chosen && entry && (
            <div className="command-palette-detail">
              <div className="command-palette-badges">
                <span className="badge ok">só mostra</span>
                <span className="badge draft" title="Ainda não conferido em equipamento real">
                  rascunho
                </span>
              </div>
              <code className="command-palette-command">{entry.command}</code>
              <p>{chosen.explain}</p>
              {chosen.read && <p className="muted small">Como ler: {chosen.read}</p>}
              {entry.note && <p className="muted small">{entry.note}</p>}
              {fields.map((field) => (
                <label key={field.name} className="field">
                  <span>{field.label}</span>
                  <input
                    value={values[field.name] ?? ""}
                    placeholder={`Ex.: ${field.example}`}
                    maxLength={80}
                    spellCheck={false}
                    autoComplete="off"
                    onChange={(e) => setValues({ ...values, [field.name]: e.target.value })}
                  />
                </label>
              ))}
              {command && (
                <p className="muted small">
                  Vai para o terminal: <code>{command}</code>
                </p>
              )}
            </div>
          )}
        </div>

        <p className="muted small">
          O comando é escrito na linha do terminal <strong>sem Enter</strong>: confira e aperte
          Enter. Atalho: Ctrl+Shift+K.
        </p>
        <div className="actions">
          <button type="button" onClick={onClose}>
            Fechar
          </button>
          <button type="submit" className="primary" disabled={!command}>
            Inserir
          </button>
        </div>
      </form>
    </Modal>
  );
}

import { useState, type FocusEvent, type FormEvent, type KeyboardEvent } from "react";

import type { HostInfo, SessionsTree } from "../../ipc/hosts";
import { hostLabel } from "../sessions/tree";
import { readPref, writePref } from "../sessions/panelPrefs";
import {
  quickSuggestions,
  resolveQuickConnect,
  type Protocol,
  type QuickTarget,
} from "./quickConnect";

interface QuickConnectBarProps {
  tree: SessionsTree | null;
  onOpenHost: (host: HostInfo) => void;
  onOpenTarget: (target: QuickTarget) => void;
  /** Nome que bate com mais de um host salvo. */
  onChoose: (hosts: HostInfo[]) => void;
}

/** Até quantos hosts a lista da seta mostra (o filtro pelo texto estreita o resto). */
const MAX_ITEMS = 50;

/**
 * Conexão rápida: IP, `host:porta` ou o nome de um host salvo. A lista de hosts salvos só abre
 * pela seta, para não cobrir a tela a cada clique no campo.
 */
export function QuickConnectBar({
  tree,
  onOpenHost,
  onOpenTarget,
  onChoose,
}: QuickConnectBarProps) {
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [listOpen, setListOpen] = useState(false);
  /** Último protocolo escolhido: é o que o Enter usa num endereço novo. */
  const [last, setLast] = useState<Protocol>(() => (readPref("quickTelnet") ? "telnet" : "ssh"));

  const items = listOpen ? quickSuggestions(tree, text).slice(0, MAX_ITEMS) : [];

  const finish = () => {
    setText("");
    setError(null);
    setListOpen(false);
  };

  const connect = () => {
    const result = resolveQuickConnect(text, tree, { fallback: last });
    if (result.kind === "error") {
      setError(result.message);
      return;
    }
    finish();
    if (result.kind === "host") onOpenHost(result.host);
    else if (result.kind === "choose") onChoose(result.hosts);
    else onOpenTarget(result.target);
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    connect();
  };

  const pick = (host: HostInfo) => {
    finish();
    onOpenHost(host);
  };

  // Fecha a lista quando o foco sai da barra (clique fora, Tab).
  const onBlur = (event: FocusEvent<HTMLFormElement>) => {
    if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setListOpen(false);
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "Escape" && listOpen) {
      event.stopPropagation();
      setListOpen(false);
    }
  };

  return (
    <form className="quick" onSubmit={submit} onBlur={onBlur} onKeyDown={onKeyDown}>
      <div className="quick-field">
        <select
          className="quick-proto"
          aria-label="Protocolo para endereço novo"
          title={
            last === "ssh"
              ? "Endereço novo abre por SSH. Host salvo usa o protocolo dele."
              : "Endereço novo abre por Telnet (texto puro: a senha passa sem criptografia). Host salvo usa o protocolo dele."
          }
          value={last}
          onChange={(event) => {
            const protocol = event.target.value === "telnet" ? "telnet" : "ssh";
            writePref("quickTelnet", protocol === "telnet");
            setLast(protocol);
          }}
        >
          <option value="ssh">SSH</option>
          <option value="telnet">Telnet</option>
        </select>
        <input
          value={text}
          placeholder="IP, nome ou host:porta"
          aria-label="Conexão rápida"
          aria-invalid={error !== null}
          spellCheck={false}
          autoComplete="off"
          maxLength={300}
          onChange={(e) => {
            setText(e.target.value);
            setError(null);
          }}
        />
        <button
          type="button"
          className="quick-arrow"
          aria-label="Hosts salvos"
          aria-expanded={listOpen}
          title="Hosts salvos"
          onClick={() => setListOpen(!listOpen)}
        >
          ▾
        </button>
        {listOpen && (
          <ul className="quick-list" role="listbox" aria-label="Hosts salvos">
            {items.map((host) => (
              <li key={host.id} role="option" aria-selected={false}>
                <button type="button" title={hostLabel(host)} onClick={() => pick(host)}>
                  {hostLabel(host)}
                  {host.protocol === "telnet" && <span className="badge-telnet">telnet</span>}
                </button>
              </li>
            ))}
            {items.length === 0 && (
              <li className="muted small pad">
                {text.trim() === "" ? "Nenhum host salvo com nome." : "Nenhum host com esse texto."}
              </li>
            )}
          </ul>
        )}
      </div>
      {error && <span className="error small">{error}</span>}
    </form>
  );
}

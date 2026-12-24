import { useState } from "react";

import type { SessionsTree } from "../ipc/hosts";
import { CredentialsSettings } from "../features/credentials/CredentialsSettings";
import { highlightEnabled, setHighlightEnabled } from "../features/terminal/highlightPref";
import { confirmPasteEnabled, setConfirmPasteEnabled } from "../features/terminal/pastePref";
import { setSplashEnabled, splashEnabled } from "./splashPref";
import { setSplashSoundEnabled, splashSoundEnabled } from "./splashSound";
import { isUiTheme, readUiTheme, setUiTheme, UI_THEMES } from "./uiTheme";
import { THEMES, themeById } from "../features/terminal/themes";
import {
  currentTheme,
  customFontSize,
  setFontSize,
  setTheme,
} from "../features/terminal/themePref";
import { MAX_FONT, MIN_FONT } from "../features/terminal/zoom";
import { Modal } from "../shared/Modal";
import type { UpdateState } from "../features/update/useUpdates";

type Section = "terminal" | "credentials";

const SECTIONS: { id: Section; label: string }[] = [
  { id: "terminal", label: "Terminal" },
  { id: "credentials", label: "Credenciais" },
];

interface SettingsMenuProps {
  version: string | null;
  tree: SessionsTree | null;
  /** Algo mudou no banco (ex.: login novo): recarregar a árvore. */
  onChanged: () => void;
  update: UpdateState;
  onCheckUpdates: () => void;
}

/** Resultado da verificação, para o rodapé. */
export function updateStatus(update: UpdateState): string {
  switch (update.kind) {
    case "checking":
      return "verificando…";
    case "upToDate":
      return "está na versão mais nova";
    case "offline":
      return "não deu para verificar (sem internet?)";
    case "available":
      return `versão ${update.info.version} disponível (faixa no topo)`;
    case "installing":
      return "instalando…";
    case "failed":
      return "a última instalação falhou";
    default:
      return "";
  }
}

/**
 * Configurações (⚙ no canto da barra): preferências do terminal e os logins salvos, fora da barra
 * de abas e da árvore. As preferências valem para este computador e mudam na hora em todas as abas.
 */
export function SettingsMenu({
  version,
  tree,
  onChanged,
  update,
  onCheckUpdates,
}: SettingsMenuProps) {
  const [open, setOpen] = useState(false);
  const [section, setSection] = useState<Section>("terminal");

  return (
    <>
      <button
        type="button"
        className="icon-button"
        aria-label="Configurações"
        aria-haspopup="dialog"
        title="Configurações"
        onClick={() => setOpen(true)}
      >
        ⚙
      </button>
      {open && (
        <Modal title="Configurações" scope="window" size="wide" onCancel={() => setOpen(false)}>
          <div className="settings-window">
            <nav className="settings-nav" aria-label="Seções">
              {SECTIONS.map((s) => (
                <button
                  key={s.id}
                  type="button"
                  aria-current={section === s.id ? "page" : undefined}
                  className={section === s.id ? "active" : undefined}
                  onClick={() => setSection(s.id)}
                >
                  {s.label}
                </button>
              ))}
            </nav>
            <div className="settings-body">
              {section === "terminal" && <TerminalSettings />}
              {section === "credentials" &&
                (tree ? (
                  <CredentialsSettings tree={tree} onChanged={onChanged} />
                ) : (
                  <p className="muted small">Carregando os logins…</p>
                ))}
            </div>
          </div>
          <div className="actions settings-actions">
            <span className="muted small settings-footer">
              Rumvex{version ? ` v${version}` : ""} · criado por Esley Leal ·
              linkedin.com/in/esleyleal
              {updateStatus(update) && ` · ${updateStatus(update)}`}
            </span>
            <button
              type="button"
              disabled={update.kind === "checking" || update.kind === "installing"}
              onClick={onCheckUpdates}
            >
              Verificar atualizações
            </button>
            <button type="button" className="primary" onClick={() => setOpen(false)}>
              Fechar
            </button>
          </div>
        </Modal>
      )}
    </>
  );
}

/** Tamanhos oferecidos (os mesmos limites do zoom). */
const FONT_SIZES = Array.from({ length: MAX_FONT - MIN_FONT + 1 }, (_, i) => MIN_FONT + i);

function TerminalSettings() {
  const [colors, setColors] = useState(highlightEnabled);
  const [confirmPaste, setConfirmPaste] = useState(confirmPasteEnabled);
  const [splash, setSplash] = useState(splashEnabled);
  const [splashSound, setSplashSound] = useState(splashSoundEnabled);
  const [themeId, setThemeId] = useState(() => currentTheme().id);
  const [fontSize, setFontSizeValue] = useState(customFontSize);
  const [uiTheme, setUiThemeId] = useState(readUiTheme);

  return (
    <div>
      <label className="settings-row">
        <span>
          Tema da interface
          <span className="muted small settings-hint">
            barras, botões e janelas; não muda o terminal nem as cores dos fabricantes
          </span>
        </span>
        <select
          value={uiTheme}
          onChange={(event) => {
            const id = event.target.value;
            if (!isUiTheme(id)) return;
            setUiTheme(id);
            setUiThemeId(id);
          }}
        >
          {UI_THEMES.map((theme) => (
            <option key={theme.id} value={theme.id}>
              {theme.label}
            </option>
          ))}
        </select>
      </label>
      <label className="settings-row">
        <span>Tema do terminal</span>
        <select
          value={themeId}
          onChange={(event) => {
            const id = themeById(event.target.value).id;
            setTheme(id);
            setThemeId(id);
          }}
        >
          {THEMES.map((theme) => (
            <option key={theme.id} value={theme.id}>
              {theme.label}
            </option>
          ))}
        </select>
      </label>
      <label className="settings-row">
        <span>
          Tamanho da fonte
          <span className="muted small settings-hint">
            padrão de todas as abas; Ctrl + roda do mouse ainda ajusta cada aba
          </span>
        </span>
        <select
          value={fontSize === null ? "" : String(fontSize)}
          onChange={(event) => {
            const size = event.target.value === "" ? null : Number(event.target.value);
            setFontSize(size);
            setFontSizeValue(customFontSize());
          }}
        >
          <option value="">Do tema ({themeById(themeId).fontSize} px)</option>
          {FONT_SIZES.map((size) => (
            <option key={size} value={size}>
              {size} px
            </option>
          ))}
        </select>
      </label>
      <div className="settings-row">
        <span id="settings-colors">
          Destaque de cores
          <span className="muted small settings-hint">
            up, down, IPs, interfaces e erros em equipamentos sem cor própria
          </span>
        </span>
        {/* Só o botão liga/desliga: clicar no texto não muda nada sem querer. */}
        <button
          type="button"
          role="switch"
          aria-checked={colors}
          aria-labelledby="settings-colors"
          className={colors ? "switch on" : "switch"}
          onClick={() => {
            setHighlightEnabled(!colors);
            setColors(!colors);
          }}
        >
          {colors ? "Ligado" : "Desligado"}
        </button>
      </div>
      <div className="settings-row">
        <span id="settings-paste">
          Confirmar ao colar comandos
          <span className="muted small settings-hint">
            texto com Enter, colado com o botão direito (cada linha vira um comando); o Ctrl+V nunca
            pergunta
          </span>
        </span>
        <button
          type="button"
          role="switch"
          aria-checked={confirmPaste}
          aria-labelledby="settings-paste"
          className={confirmPaste ? "switch on" : "switch"}
          onClick={() => {
            setConfirmPasteEnabled(!confirmPaste);
            setConfirmPaste(!confirmPaste);
          }}
        >
          {confirmPaste ? "Ligado" : "Desligado"}
        </button>
      </div>
      <div className="settings-row">
        <span id="settings-splash">
          Animação de abertura
          <span className="muted small settings-hint">
            a bússola do Rumvex ao abrir (qualquer tecla ou clique pula)
          </span>
        </span>
        <button
          type="button"
          role="switch"
          aria-checked={splash}
          aria-labelledby="settings-splash"
          className={splash ? "switch on" : "switch"}
          onClick={() => {
            setSplashEnabled(!splash);
            setSplash(!splash);
          }}
        >
          {splash ? "Ligado" : "Desligado"}
        </button>
      </div>
      <div className="settings-row">
        <span id="settings-splash-sound">
          Som na abertura
          <span className="muted small settings-hint">
            o tic-tic da bússola ao abrir; desligue em plantão ou sala compartilhada
          </span>
        </span>
        <button
          type="button"
          role="switch"
          aria-checked={splashSound}
          aria-labelledby="settings-splash-sound"
          className={splashSound ? "switch on" : "switch"}
          onClick={() => {
            setSplashSoundEnabled(!splashSound);
            setSplashSound(!splashSound);
          }}
        >
          {splashSound ? "Ligado" : "Desligado"}
        </button>
      </div>
    </div>
  );
}

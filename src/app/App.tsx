import { useCallback, useEffect, useMemo, useReducer, useRef, useState } from "react";

import { getAppInfo, type AppInfo } from "../ipc/app";
import { isCommandError } from "../ipc/error";
import { setHistoryEnabled, type HistoryStatus } from "../ipc/history";
import { getSessionsTree, type HostInfo, type SessionsTree } from "../ipc/hosts";
import type { ShellKind } from "../ipc/session";
import { SessionsPanel } from "../features/sessions/SessionsPanel";
import { SshTab, type SshTabInfo } from "../features/ssh/SshTab";
import { TelnetTab } from "../features/telnet/TelnetTab";
import { SerialTab } from "../features/serial/SerialTab";
import { SerialConnectDialog } from "../features/serial/SerialConnectDialog";
import { NewTabMenu } from "./NewTabMenu";
import {
  SessionLinksContext,
  buildIndex,
  type SessionLinks,
} from "../features/terminal/sessionLinks";
import { isMainWindow, openWindow, windowTarget, type WindowTarget } from "../ipc/window";
import { openChat, showChatDownload } from "../ipc/chat";
import { HistoryPanel } from "../features/history/HistoryPanel";
import { UpdateBanner } from "../features/update/UpdateBanner";
import { useUpdates } from "../features/update/useUpdates";
import { SettingsMenu } from "./SettingsMenu";
import { Splash } from "./Splash";
import { shouldShowSplash } from "./splashPref";
import { QuickConnectBar } from "../features/ssh/QuickConnectBar";
import { formatTarget } from "../features/ssh/target";
import { hostLabel } from "../features/sessions/tree";
import { Modal } from "../shared/Modal";
import {
  emptyTabs,
  TAB_DRAG_TYPE,
  sessionKey,
  tabSessionKey,
  tabsReducer,
  type TabTarget,
} from "../features/tabs/tabsReducer";
import { TabMenu, type TabClose } from "./TabMenu";
import { EmptyState } from "./EmptyState";
import { clampWidth, readWidth, writeWidth } from "./sidebarWidth";
import { Splitter } from "./Splitter";
import { localDriver } from "../features/terminal/localDriver";
import { TerminalView } from "../features/terminal/TerminalView";
import { IS_LINUX } from "../shared/platform";

const HISTORY_HINT: Record<Exclude<HistoryStatus, "off">, string> = {
  waiting: "Histórico ligado: começa a guardar quando o prompt do equipamento aparecer",
  recording: "Guardando o histórico desta sessão",
  failed: "Não foi possível guardar o histórico desta sessão. O terminal funciona normalmente.",
};

/** Começa com uma aba do shell padrão (PowerShell 5.1; no Linux, o do usuário). */
const initialTabs = tabsReducer(emptyTabs, {
  type: "open",
  target: { kind: "local", shell: IS_LINUX ? "system" : "powershell" },
});

/** Aba de shell local. O driver é criado uma vez por aba. */
function LocalTab({ shell, active }: { shell: ShellKind; active: boolean }) {
  const driver = useMemo(() => localDriver(shell), [shell]);
  return <TerminalView driver={driver} bufferInput active={active} />;
}

export function App() {
  // Janela extra começa vazia: só a aba do equipamento que pediram para ela.
  const [state, dispatch] = useReducer(tabsReducer, null, () =>
    isMainWindow() ? initialTabs : emptyTabs,
  );
  // Arrastar abas: qual está sendo arrastada e onde vai cair.
  const draggedTab = useRef<number | null>(null);
  const [tabDrop, setTabDrop] = useState<{ id: number; where: "before" | "after" } | null>(null);
  // Ordem fixa (a de abertura): mover o terminal na página faria a tela dele perder a rolagem.
  const terminalTabs = [...state.tabs].sort((a, b) => a.id - b.id);
  /** Janela principal (as extras, abertas por "Nova janela", não verificam atualizações). */
  const [mainWindow] = useState(isMainWindow);
  const updates = useUpdates(mainWindow);
  /** Erro ao abrir uma janela nova. */
  const [windowError, setWindowError] = useState<string | null>(null);
  /** Último arquivo baixado no chat do Claude (aviso com "Mostrar na pasta"). */
  const [chatDownload, setChatDownload] = useState<{ id: number; name: string } | null>(null);
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [tree, setTree] = useState<SessionsTree | null>(null);
  const [treeError, setTreeError] = useState<string | null>(null);
  const [showSessions, setShowSessions] = useState(true);
  /** Largura da barra de sessões (arrastando a borda); `null` = automática. */
  const [sessionsWidth, setSessionsWidth] = useState<number | null>(() => {
    // Janela menor que da última vez: a largura salva não pode engolir o terminal.
    const saved = readWidth();
    return saved === null ? null : clampWidth(saved, window.innerWidth);
  });
  const sessionsRef = useRef<HTMLElement | null>(null);
  const resizeSessions = (width: number | null) => {
    const next = width === null ? null : clampWidth(width, window.innerWidth);
    setSessionsWidth(next);
    writeWidth(next);
  };
  /** Nome digitado que bate com mais de um host salvo. */
  const [choices, setChoices] = useState<HostInfo[] | null>(null);
  /** Clique direito numa aba. */
  const [tabMenu, setTabMenu] = useState<{ id: number; x: number; y: number } | null>(null);
  /** Último pedido de backup: aba e um número que muda a cada pedido. */
  const [backup, setBackup] = useState<{ id: number; nonce: number } | null>(null);
  /** Equipamento com o histórico aberto. */
  const [historyHost, setHistoryHost] = useState<HostInfo | null>(null);
  /** Abas a fechar, esperando a confirmação. */
  const [closing, setClosing] = useState<number[] | null>(null);
  /** Só a resposta da última recarga vale (recargas podem se cruzar). */
  const treeRequest = useRef(0);

  const reloadTree = useCallback(() => {
    const request = ++treeRequest.current;
    getSessionsTree()
      .then((next) => {
        if (request !== treeRequest.current) return;
        setTree(next);
        setTreeError(null);
      })
      .catch((error: unknown) => {
        if (request !== treeRequest.current) return;
        setTreeError(isCommandError(error) ? error.message : "erro ao carregar as sessões");
      });
  }, []);

  useEffect(() => {
    getAppInfo()
      .then(setInfo)
      .catch(() => undefined);
    reloadTree();
  }, [reloadTree]);

  /** Diálogo de conexão serial (escolher porta e velocidade) aberto. */
  const [serialOpen, setSerialOpen] = useState(false);
  /** Aviso rápido (ex.: atalho de gravação); some sozinho. */
  const [flash, setFlash] = useState<string | null>(null);
  const flashTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const showFlash = useCallback((text: string) => {
    setFlash(text);
    clearTimeout(flashTimer.current);
    flashTimer.current = setTimeout(() => setFlash(null), 2800);
  }, []);

  const openTab = (target: TabTarget) => dispatch({ type: "open", target });

  const openHost = (host: HostInfo) =>
    openTab({ kind: host.protocol, address: host.address, port: host.port });

  const openInWindow = (target: WindowTarget) => {
    openWindow(target).catch((error: unknown) =>
      setWindowError(isCommandError(error) ? error.message : "não foi possível abrir a janela"),
    );
  };

  // Janela extra: abre o equipamento que pediram para ela (uma vez).
  useEffect(() => {
    if (mainWindow) return;
    windowTarget()
      .then((target) => {
        if (!target) return;
        dispatch({
          type: "open",
          target: { kind: target.protocol, address: target.address, port: target.port },
        });
      })
      .catch(() => undefined);
  }, [mainWindow]);

  // Ctrl+Shift+W fecha a aba ativa (como no Windows Terminal). Ctrl+W sozinho continua indo ao
  // equipamento: no Cisco e no bash ele apaga a última palavra. Captura antes do terminal, para
  // o atalho não chegar ao equipamento; com uma janela de diálogo aberta, não fecha nada.
  const activeIdRef = useRef(state.activeId);
  useEffect(() => {
    activeIdRef.current = state.activeId;
  });
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const closeTab =
        event.ctrlKey && event.shiftKey && !event.altKey && !event.metaKey && event.code === "KeyW";
      if (!closeTab) return;
      event.preventDefault();
      event.stopPropagation();
      if (event.repeat || document.querySelector('[role="dialog"]')) return;
      const id = activeIdRef.current;
      if (id !== null) dispatch({ type: "close", id });
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, []);

  // Ctrl+Shift+G liga/desliga a gravação do histórico da aba ativa (só equipamento salvo).
  const toggleRecording = useCallback(() => {
    const tab = state.tabs.find((t) => t.id === activeIdRef.current);
    if (!tab || (tab.target.kind !== "ssh" && tab.target.kind !== "telnet")) {
      showFlash("Abra um equipamento SSH/Telnet salvo para gravar o histórico.");
      return;
    }
    const key = tabSessionKey(tab.target);
    const host = tree?.hosts.find((h) => sessionKey(h.protocol, h.address, h.port) === key);
    if (!host) {
      showFlash("Conecte o equipamento (ele é salvo ao conectar) para gravar.");
      return;
    }
    const on = tab.history === "recording" || tab.history === "waiting";
    setHistoryEnabled(host.id, !on).then(
      () => {
        showFlash(on ? "Gravação do histórico parada." : "Gravando o histórico desta sessão…");
        reloadTree();
      },
      () => showFlash("Não foi possível mudar a gravação do histórico."),
    );
  }, [state.tabs, tree, reloadTree, showFlash]);
  const toggleRecordingRef = useRef(toggleRecording);
  useEffect(() => {
    toggleRecordingRef.current = toggleRecording;
  });
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const record =
        event.ctrlKey && event.shiftKey && !event.altKey && !event.metaKey && event.code === "KeyG";
      if (!record) return;
      event.preventDefault();
      event.stopPropagation();
      if (event.repeat || document.querySelector('[role="dialog"]')) return;
      toggleRecordingRef.current();
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, []);

  // IP de sessão salva no terminal: nome ao passar o mouse, duplo clique abre.
  const openRef = useRef(openHost);
  useEffect(() => {
    openRef.current = openHost;
  });
  const sessionLinks = useMemo<SessionLinks | null>(() => {
    if (!tree) return null;
    const folders = new Map(tree.folders.map((f) => [f.id, f.name]));
    const index = buildIndex(tree.hosts, (id) => (id === null ? null : (folders.get(id) ?? null)));
    return {
      find: (ip) => index.get(ip) ?? [],
      open: (hosts) => {
        const [first] = hosts;
        if (hosts.length === 1 && first) openRef.current(first);
        else if (hosts.length > 1) setChoices(hosts);
      },
    };
  }, [tree]);

  /** Uma aba fecha direto; várias pedem confirmação (as conexões caem). */
  const closeTabs = (what: TabClose, id: number) => {
    if (what === "this") {
      dispatch({ type: "close", id });
      return;
    }
    const ids = state.tabs.filter((tab) => what === "all" || tab.id !== id).map((tab) => tab.id);
    if (ids.length > 0) setClosing(ids);
  };

  /** Conexões abertas, para a árvore marcar onde você está. */
  const openSessions = useMemo(() => {
    const keys = new Set<string>();
    let active: string | null = null;
    for (const tab of state.tabs) {
      const key = tabSessionKey(tab.target);
      if (key === null) continue;
      keys.add(key);
      if (tab.id === state.activeId) active = key;
    }
    return { keys, active };
  }, [state.tabs, state.activeId]);

  const closeMenu = useCallback(() => setTabMenu(null), []);
  /** Abertura com a marca: só na janela principal, ao abrir o app. */
  const [splash, setSplash] = useState(() => isMainWindow() && shouldShowSplash());
  const hideSplash = useCallback(() => setSplash(false), []);

  const updateTab = useCallback(
    (id: number, tabInfo: Partial<SshTabInfo>) => dispatch({ type: "update", id, ...tabInfo }),
    [],
  );

  return (
    <div className="app">
      <header className="tabbar">
        <button
          type="button"
          aria-pressed={showSessions}
          title="Mostrar/esconder sessões salvas"
          onClick={() => setShowSessions(!showSessions)}
        >
          ☰
        </button>
        <button
          type="button"
          className="chat-button"
          title="Abre o site claude.ai numa janela isolada, à direita, com a sua conta. O Rumvex não é afiliado à Anthropic."
          onClick={() => {
            openChat((event) => setChatDownload({ id: event.id, name: event.name })).catch(
              (error: unknown) =>
                setWindowError(
                  isCommandError(error) ? error.message : "não foi possível abrir o chat",
                ),
            );
          }}
        >
          claude.ai
        </button>
        <QuickConnectBar
          tree={tree}
          onOpenHost={openHost}
          onOpenTarget={({ protocol, address, port }) => openTab({ kind: protocol, address, port })}
          onChoose={setChoices}
        />
        <div className="tabs" role="tablist">
          {state.tabs.map((tab) => (
            <div
              key={tab.id}
              role="tab"
              aria-selected={tab.id === state.activeId}
              className={
                (tab.id === state.activeId ? "tab active" : "tab") +
                (tabDrop?.id === tab.id ? ` drop-${tabDrop.where}` : "")
              }
              draggable
              onDragStart={(event) => {
                draggedTab.current = tab.id;
                event.dataTransfer.effectAllowed = "move";
                // Tipo próprio e sem texto: soltar no terminal não cola nada.
                event.dataTransfer.setData(TAB_DRAG_TYPE, "1");
              }}
              onDragEnd={() => {
                draggedTab.current = null;
                setTabDrop(null);
              }}
              onDragOver={(event) => {
                if (draggedTab.current === null) return;
                event.preventDefault();
                const rect = event.currentTarget.getBoundingClientRect();
                const where = event.clientX < rect.left + rect.width / 2 ? "before" : "after";
                const next =
                  draggedTab.current === tab.id ? null : ({ id: tab.id, where } as const);
                if (tabDrop?.id !== next?.id || tabDrop?.where !== next?.where) setTabDrop(next);
              }}
              onDrop={(event) => {
                event.preventDefault();
                const id = draggedTab.current;
                draggedTab.current = null;
                setTabDrop(null);
                if (id !== null && tabDrop?.id === tab.id) {
                  dispatch({ type: "move", id, target: tab.id, where: tabDrop.where });
                }
              }}
              title={
                `${tab.title}` +
                (tab.target.kind === "telnet" ? "\nTelnet: texto puro, sem criptografia" : "") +
                (tab.target.kind === "serial" ? "\nSerial: texto puro, por cabo" : "") +
                "\nClique com o botão direito para mais opções"
              }
              onClick={() => dispatch({ type: "activate", id: tab.id })}
              onAuxClick={(event) => {
                // Botão do meio fecha, como no navegador.
                if (event.button === 1) dispatch({ type: "close", id: tab.id });
              }}
              onContextMenu={(event) => {
                event.preventDefault();
                setTabMenu({ id: tab.id, x: event.clientX, y: event.clientY });
              }}
            >
              {tab.attention && (
                <span className="tab-attention" title="Esperando sua resposta">
                  ●
                </span>
              )}
              {tab.history !== "off" && (
                <span
                  className={`tab-history ${tab.history}`}
                  role="img"
                  aria-label={HISTORY_HINT[tab.history]}
                  title={HISTORY_HINT[tab.history]}
                />
              )}
              <span className="tab-title">{tab.title}</span>
              {(tab.target.kind === "telnet" || tab.target.kind === "serial") && (
                <span
                  className="badge-telnet"
                  title={
                    tab.target.kind === "serial"
                      ? "Serial: texto puro, por cabo (sem criptografia)"
                      : "Telnet: usuário, senha e tudo o que aparece passam sem criptografia"
                  }
                >
                  texto puro
                </span>
              )}
              {tab.legacy && (
                <span
                  className="badge-legacy"
                  title="Algoritmos legados (fracos) ligados nesta conexão"
                >
                  legado
                </span>
              )}
              <button
                type="button"
                className="tab-close"
                aria-label={`Fechar ${tab.title}`}
                title="Fechar (Ctrl+Shift+W)"
                onClick={(event) => {
                  event.stopPropagation();
                  dispatch({ type: "close", id: tab.id });
                }}
              >
                ×
              </button>
            </div>
          ))}
        </div>
        <NewTabMenu
          onOpen={(shell) => openTab({ kind: "local", shell })}
          onSerial={() => setSerialOpen(true)}
        />
        <SettingsMenu
          version={info?.version ?? null}
          tree={tree}
          onChanged={reloadTree}
          update={updates.state}
          onCheckUpdates={() => void updates.check()}
        />
      </header>
      {splash && <Splash onDone={hideSplash} />}
      {chatDownload && (
        <div className="chat-download" role="status">
          <span>
            Claude: <strong>{chatDownload.name}</strong> salvo em Downloads
          </span>
          <button
            type="button"
            onClick={() => {
              showChatDownload(chatDownload.id).catch((error: unknown) =>
                setWindowError(
                  isCommandError(error) ? error.message : "não foi possível abrir a pasta",
                ),
              );
              setChatDownload(null);
            }}
          >
            Mostrar na pasta
          </button>
          <button type="button" title="Fechar" onClick={() => setChatDownload(null)}>
            ×
          </button>
        </div>
      )}
      <UpdateBanner
        state={updates.state}
        dismissed={updates.dismissed}
        openTabs={state.tabs.length}
        onInstall={updates.install}
        onDismiss={updates.dismiss}
      />
      {tabMenu && (
        <TabMenu
          x={tabMenu.x}
          y={tabMenu.y}
          total={state.tabs.length}
          onBackup={
            ["local", "serial"].includes(
              state.tabs.find((t) => t.id === tabMenu.id)?.target.kind ?? "local",
            )
              ? undefined
              : () => {
                  const id = tabMenu.id;
                  dispatch({ type: "activate", id });
                  setBackup((current) => ({ id, nonce: (current?.nonce ?? 0) + 1 }));
                }
          }
          onHistory={(() => {
            const target = state.tabs.find((t) => t.id === tabMenu.id)?.target;
            const key = target ? tabSessionKey(target) : null;
            const host = tree?.hosts.find((h) => sessionKey(h.protocol, h.address, h.port) === key);
            return host && (() => setHistoryHost(host));
          })()}
          onCopy={(() => {
            const target = state.tabs.find((t) => t.id === tabMenu.id)?.target;
            if (!target || (target.kind !== "ssh" && target.kind !== "telnet")) return undefined;
            return () => {
              const key = tabSessionKey(target);
              const host = tree?.hosts.find(
                (h) => sessionKey(h.protocol, h.address, h.port) === key,
              );
              const label = formatTarget(
                target.address,
                target.port,
                target.kind === "telnet" ? 23 : 22,
              );
              const text = host?.description ? `${label} — ${host.description}` : label;
              void navigator.clipboard.writeText(text).catch(() => undefined);
            };
          })()}
          onNewWindow={(() => {
            const target = state.tabs.find((t) => t.id === tabMenu.id)?.target;
            if (!target || target.kind === "local" || target.kind === "serial") return undefined;
            return () =>
              openInWindow({
                protocol: target.kind,
                address: target.address,
                port: target.port ?? (target.kind === "telnet" ? 23 : 22),
              });
          })()}
          onClose={closeMenu}
          onChoose={(what) => closeTabs(what, tabMenu.id)}
        />
      )}
      {historyHost && (
        <HistoryPanel
          hostId={historyHost.id}
          label={hostLabel(historyHost)}
          onClose={() => setHistoryHost(null)}
        />
      )}
      {closing && (
        <Modal title="Fechar abas" onCancel={() => setClosing(null)} scope="window">
          <div className="form">
            <p>
              Fechar {closing.length} {closing.length === 1 ? "aba" : "abas"}? As conexões abertas
              nelas serão encerradas.
            </p>
            <div className="actions">
              <button type="button" onClick={() => setClosing(null)}>
                Cancelar
              </button>
              <button
                type="button"
                className="danger"
                autoFocus
                onClick={() => {
                  dispatch({ type: "closeMany", ids: closing });
                  setClosing(null);
                }}
              >
                Fechar {closing.length}
              </button>
            </div>
          </div>
        </Modal>
      )}
      {flash && (
        <div className="flash-toast" role="status">
          {flash}
        </div>
      )}
      {serialOpen && (
        <SerialConnectDialog
          onCancel={() => setSerialOpen(false)}
          onConnect={(path, baud) => {
            setSerialOpen(false);
            openTab({ kind: "serial", path, baud });
          }}
        />
      )}
      {windowError && (
        <Modal title="Nova janela" onCancel={() => setWindowError(null)} scope="window">
          <div className="form">
            <p>{windowError}</p>
            <div className="actions">
              <button type="button" autoFocus onClick={() => setWindowError(null)}>
                Fechar
              </button>
            </div>
          </div>
        </Modal>
      )}
      {choices && (
        <Modal title="Mais de uma sessão salva" onCancel={() => setChoices(null)} scope="window">
          <div className="form">
            <p className="muted small">Escolha em qual conectar:</p>
            {choices.map((host, index) => (
              <button
                key={host.id}
                type="button"
                autoFocus={index === 0}
                onClick={() => {
                  setChoices(null);
                  openHost(host);
                }}
              >
                {hostLabel(host)}
                {host.protocol === "telnet" && <span className="badge-telnet">telnet</span>}
              </button>
            ))}
            <div className="actions">
              <button type="button" onClick={() => setChoices(null)}>
                Cancelar
              </button>
            </div>
          </div>
        </Modal>
      )}
      <SessionLinksContext.Provider value={sessionLinks}>
        <div className="body">
          {showSessions && (
            <SessionsPanel
              tree={tree}
              loadError={treeError}
              onOpenHost={openHost}
              onOpenWindow={(host) =>
                openInWindow({ protocol: host.protocol, address: host.address, port: host.port })
              }
              onHistory={setHistoryHost}
              onChanged={reloadTree}
              openSessions={openSessions}
              width={sessionsWidth}
              panelRef={sessionsRef}
            />
          )}
          {showSessions && (
            <Splitter
              panel={() => sessionsRef.current}
              onResize={resizeSessions}
              onReset={() => resizeSessions(null)}
            />
          )}
          <main className="terminals">
            {terminalTabs.map((tab) =>
              tab.target.kind === "local" ? (
                <LocalTab
                  key={tab.id}
                  shell={tab.target.shell}
                  active={tab.id === state.activeId}
                />
              ) : tab.target.kind === "serial" ? (
                <SerialTab
                  key={tab.id}
                  path={tab.target.path}
                  baud={tab.target.baud}
                  active={tab.id === state.activeId}
                  onInfo={(tabInfo) => updateTab(tab.id, tabInfo)}
                  onClose={() => dispatch({ type: "close", id: tab.id })}
                />
              ) : tab.target.kind === "telnet" ? (
                <TelnetTab
                  key={tab.id}
                  address={tab.target.address}
                  port={tab.target.port}
                  active={tab.id === state.activeId}
                  tree={tree}
                  onInfo={(tabInfo) => updateTab(tab.id, tabInfo)}
                  onSaved={reloadTree}
                  onClose={() => dispatch({ type: "close", id: tab.id })}
                  onOpenSsh={() =>
                    dispatch({ type: "switchProtocol", id: tab.id, protocol: "ssh" })
                  }
                  backupRequest={backup?.id === tab.id ? backup.nonce : 0}
                />
              ) : (
                <SshTab
                  key={tab.id}
                  address={tab.target.address}
                  port={tab.target.port}
                  active={tab.id === state.activeId}
                  tree={tree}
                  onInfo={(tabInfo) => updateTab(tab.id, tabInfo)}
                  onSaved={reloadTree}
                  onClose={() => dispatch({ type: "close", id: tab.id })}
                  onOpenTelnet={() =>
                    dispatch({ type: "switchProtocol", id: tab.id, protocol: "telnet" })
                  }
                  backupRequest={backup?.id === tab.id ? backup.nonce : 0}
                />
              ),
            )}
            {state.tabs.length === 0 && <EmptyState />}
          </main>
        </div>
      </SessionLinksContext.Provider>
    </div>
  );
}

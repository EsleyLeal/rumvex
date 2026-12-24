import { useCallback, useEffect, useReducer, useRef, useState } from "react";

import type { HistoryStatus } from "../../ipc/history";
import { isCommandError } from "../../ipc/error";
import { setHostCredential, type CredentialInfo, type SessionsTree } from "../../ipc/hosts";
import { writeSession, type SessionId } from "../../ipc/session";
import { sendLogin } from "../../ipc/telnet";

import { Modal } from "../../shared/Modal";
import { NamingBar } from "../ssh/NamingBar";
import { formatTarget, sshTitle } from "../ssh/target";
import type { TerminalDriver, TerminalHandle } from "../terminal/handle";
import { TerminalView } from "../terminal/TerminalView";
import { BackupGate } from "../backup/BackupPanel";
import { runPaged } from "../backup/runBackup";
import { initialTelnetState, TELNET_PORT, telnetReducer } from "./telnetConnection";
import {
  autoLogin,
  autoMessage,
  rememberAfter,
  waitForLoginPrompt,
  type AutoResult,
} from "./autoLogin";
import type { FillIo } from "./loginFill";
import { TelnetLoginModal, type LoginAsk } from "./TelnetLoginModal";
import { createTelnetController, type TelnetController } from "./telnetController";

/** Uma conexão da aba; `alive` vira `false` ao reconectar ou fechar. */
interface Connection {
  alive: boolean;
}

interface TelnetTabProps {
  address: string;
  port?: number;
  active: boolean;
  /** Logins salvos e o login usado por último em cada host. */
  tree: SessionsTree | null;
  onInfo: (info: { title: string; history: HistoryStatus }) => void;
  /** Host ou nome salvos mudaram. */
  onSaved: () => void;
  onClose: () => void;
  /** Reabre esta aba por SSH (Telnet recusado na porta 23 faz isso sozinho). */
  onOpenSsh?: () => void;
  /** Muda a cada pedido de backup (menu da aba). */
  backupRequest?: number;
}

/**
 * Uma aba Telnet. Quando o equipamento pede login, o Rumvex entra sozinho com o login lembrado
 * neste host (uma tentativa). Sem login lembrado, ou se ele for recusado, abre a janela de login.
 */
export function TelnetTab({
  address,
  port,
  active,
  tree,
  onInfo,
  onSaved,
  onClose,
  onOpenSsh,
  backupRequest = 0,
}: TelnetTabProps) {
  const [state, dispatch] = useReducer(telnetReducer, initialTelnetState(address, port));
  const controllerRef = useRef<TelnetController | null>(null);
  const terminalRef = useRef<TerminalHandle | null>(null);
  /** O mesmo terminal, para a janela de backup (ref não pode ser lida na renderização). */
  const [terminal, setTerminal] = useState<TerminalHandle | null>(null);
  // Pedido de backup pelo menu da aba (ajuste durante a renderização, sem efeito).
  const [seenBackup, setSeenBackup] = useState(backupRequest);
  const [backupOpen, setBackupOpen] = useState(false);
  if (backupRequest !== seenBackup) {
    setSeenBackup(backupRequest);
    setBackupOpen(true);
  }

  // Marcados com a sessão: de uma conexão antiga, não aparecem.
  const [ask, setAsk] = useState<{ sessionId: SessionId; ask: LoginAsk } | null>(null);
  const [notice, setNotice] = useState<{ sessionId: SessionId; text: string } | null>(null);
  /** Login automático em andamento (nome do login). */
  const [entering, setEntering] = useState<{ sessionId: SessionId; name: string } | null>(null);
  /** Conexão atual: ao reconectar ou fechar, o login em andamento para de digitar. */
  const connection = useRef<Connection>({ alive: false });
  const onSavedRef = useRef(onSaved);
  const onInfoRef = useRef(onInfo);
  const treeRef = useRef(tree);
  const hostIdRef = useRef(state.hostId);
  useEffect(() => {
    onSavedRef.current = onSaved;
    onInfoRef.current = onInfo;
    treeRef.current = tree;
    hostIdRef.current = state.hostId;
  });

  const typedCount = () => terminalRef.current?.inputCount() ?? 0;

  /**
   * Entrada e saída do login automático. Cancelado se a conexão acabou ou se o usuário digitou
   * qualquer coisa desde `typedBase` (a senha dele nunca se mistura com a salva).
   */
  const loginIo = useCallback(
    (
      sessionId: SessionId,
      conn: Connection,
      credentialId: number | null,
      typedBase: number,
    ): FillIo => {
      const cancelled = () => !conn.alive || typedCount() !== typedBase;
      return {
        readLine: () => terminalRef.current?.currentLine() ?? Promise.resolve(""),
        send: (field) =>
          cancelled()
            ? Promise.resolve()
            : credentialId === null
              ? Promise.reject(new Error("sem login"))
              : sendLogin(sessionId, credentialId, field),
        sendText: (text) => (cancelled() ? Promise.resolve() : writeSession(sessionId, text)),
        runCommand: async (command) => {
          const terminal = terminalRef.current;
          if (cancelled() || !terminal) return;
          await runPaged(
            {
              currentLine: () => terminal.currentLine(),
              send: (text) => (conn.alive ? terminal.send(text) : Promise.resolve()),
              onOutput: (listener) => terminal.onOutput(listener),
              typed: () => terminal.inputCount(),
            },
            command,
          );
        },
        sleep: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
        cancelled,
      };
    },
    [],
  );

  /**
   * Entra com o login: uma tentativa. Recusado = janela de login de novo. Devolve o resultado
   * (`null` se deu erro), para quem chamou decidir se lembra ou esquece o login no host.
   */
  const login = useCallback(
    (
      sessionId: SessionId,
      conn: Connection,
      credential: CredentialInfo,
    ): Promise<AutoResult | null> => {
      setNotice(null);
      setEntering({ sessionId, name: credential.name });
      return autoLogin(loginIo(sessionId, conn, credential.id, typedCount()), credential)
        .then((result) => {
          if (!conn.alive) return result;
          if (result === "cancelled") {
            setNotice({ sessionId, text: "Login automático parado: você digitou no terminal." });
          } else if (result === "refused") {
            setAsk({ sessionId, ask: { reason: "refused", name: credential.name } });
          } else {
            const text = autoMessage(result);
            if (text) setNotice({ sessionId, text });
          }
          return result;
        })
        .catch((e: unknown) => {
          if (!conn.alive) return null;
          setNotice({
            sessionId,
            text: isCommandError(e) ? e.message : "erro inesperado no login",
          });
          return null;
        })
        .finally(() => {
          if (conn.alive) setEntering(null);
        });
    },
    [loginIo],
  );

  // A cada conexão: espera o pedido de login e entra com o login lembrado neste host.
  useEffect(() => {
    const sessionId = state.sessionId;
    if (sessionId === null) return;
    const conn: Connection = { alive: true };
    connection.current = conn;
    const typedBase = typedCount();
    void waitForLoginPrompt(loginIo(sessionId, conn, null, typedBase)).then((found) => {
      // Usuário já digitando (ex.: o próprio usuário): o login é dele.
      if (found !== "loginPrompt" || !conn.alive || typedCount() !== typedBase) return;
      const current = treeRef.current;
      const host = current?.hosts.find((h) => h.id === hostIdRef.current);
      const remembered = current?.credentials.find((c) => c.id === host?.credentialId && c.telnet);
      if (!remembered) {
        setAsk({ sessionId, ask: { reason: "new" } });
        return;
      }
      void login(sessionId, conn, remembered).then((result) => {
        // Recusado (ou sem resposta depois da senha): esquece no host. A próxima conexão
        // pergunta em vez de digitar a senha errada de novo (evita bloquear a conta).
        if (rememberAfter(result, "remembered") !== "forget" || !host) return;
        // Só se o host ainda está com esse login: o usuário pode ter escolhido outro nesse meio
        // tempo, e esse não pode ser apagado.
        const now = treeRef.current?.hosts.find((h) => h.id === host.id);
        if (!now || now.credentialId !== remembered.id) return;
        void setHostCredential(host.id, null).then(
          () => {
            onSavedRef.current();
            if (result === "timeout" && conn.alive) {
              setNotice({
                sessionId,
                text: "O equipamento não confirmou o login (ou o enable). Na próxima conexão o Rumvex vai perguntar o login em vez de digitar a senha.",
              });
            }
          },
          () => undefined,
        );
      });
    });
    return () => {
      conn.alive = false;
    };
  }, [state.sessionId, loginIo, login]);

  // Lido uma vez pelo TerminalView: um controlador por terminal.
  const driver = useCallback<TerminalDriver>(
    (terminal) => {
      terminalRef.current = terminal;
      setTerminal(terminal);
      const controller = createTelnetController({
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

  const title = sshTitle(state.address, state.port, state.description, TELNET_PORT);
  useEffect(() => {
    onInfoRef.current({ title, history: state.history });
  }, [title, state.history]);

  const { phase } = state;
  const target = formatTarget(state.address, state.port, TELNET_PORT);

  // Porta 23 recusada: o equipamento está de pé e não fala Telnet (switch só com SSH).
  // A aba passa sozinha para SSH. Só nesse sentido: SSH nunca cai sozinho para texto puro.
  const refusedOnDefault =
    phase.kind === "failed" &&
    phase.error.kind === "refused" &&
    (state.port === undefined || state.port === TELNET_PORT);
  const onOpenSshRef = useRef(onOpenSsh);
  useEffect(() => {
    onOpenSshRef.current = onOpenSsh;
  });
  useEffect(() => {
    if (refusedOnDefault) onOpenSshRef.current?.();
  }, [refusedOnDefault]);

  const retry = () => controllerRef.current?.start();
  const focusTerminal = () => controllerRef.current?.focusTerminal();
  const savedHost = tree?.hosts.find((host) => host.id === state.hostId);

  const chooseLogin = (credential: CredentialInfo) => {
    setAsk(null);
    focusTerminal();
    const sessionId = state.sessionId;
    const hostId = state.hostId;
    if (sessionId === null) return;
    const conn = connection.current;
    if (!conn.alive) return;
    // Só lembra no host depois que o equipamento aceitou (prompt `>`/`#`). Senha errada nunca
    // fica salva para ser digitada sozinha na próxima conexão.
    void login(sessionId, conn, credential).then((result) => {
      if (
        rememberAfter(result, "chosen") !== "remember" ||
        hostId === null ||
        savedHost?.credentialId === credential.id
      ) {
        return;
      }
      void setHostCredential(hostId, credential.id).then(
        () => onSavedRef.current(),
        () => {
          if (conn.alive) {
            setNotice({ sessionId, text: "Não deu para lembrar o login neste host." });
          }
        },
      );
    });
  };

  return (
    <div className={active ? "pane" : "pane hidden"}>
      <TerminalView
        driver={driver}
        bufferInput={false}
        active={active}
        takeFocus={phase.kind !== "failed"}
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
            terminalRef.current?.focus();
          }}
        />
      )}

      {phase.kind === "ended" && (
        <div className="session-bar" role="status">
          <span className={phase.lost ? "warning-text" : "muted"}>
            {phase.lost ? "Conexão perdida." : "Sessão encerrada."}
          </span>
          <button type="button" className="primary" onClick={retry}>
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

      {phase.kind === "connected" && entering?.sessionId === state.sessionId && (
        <div className="session-bar login-bar" role="status">
          <span className="muted small">
            Entrando com “{entering.name}”… tecle algo no terminal para parar.
          </span>
        </div>
      )}

      {phase.kind === "connected" &&
        entering?.sessionId !== state.sessionId &&
        notice?.sessionId === state.sessionId && (
          <div className="session-bar login-bar" role="status">
            <span className="warning-text small">{notice.text}</span>
            <button
              type="button"
              className="link"
              aria-label="Fechar aviso"
              title="Fechar"
              onClick={() => {
                setNotice(null);
                focusTerminal();
              }}
            >
              ×
            </button>
          </div>
        )}

      {active && phase.kind === "connected" && ask?.sessionId === state.sessionId && (
        <TelnetLoginModal
          ask={ask.ask}
          target={target}
          credentials={(tree?.credentials ?? []).filter((c) => c.telnet)}
          groups={tree?.credentialGroups ?? []}
          onChosen={chooseLogin}
          onCancel={() => {
            setAsk(null);
            focusTerminal();
          }}
        />
      )}

      {active && phase.kind === "failed" && !(refusedOnDefault && onOpenSsh) && (
        <Modal title={`Não foi possível conectar a ${target} por Telnet`} onCancel={onClose}>
          <div className="form">
            <p>{phase.error.message.charAt(0).toUpperCase() + phase.error.message.slice(1)}.</p>
            {phase.error.kind === "refused" && (
              <p className="muted small">
                O equipamento respondeu, mas não aceita Telnet nesta porta. Talvez ele use SSH.
              </p>
            )}
            <div className="actions">
              <button type="button" onClick={onClose}>
                Fechar aba
              </button>
              {onOpenSsh && (
                <button type="button" onClick={onOpenSsh}>
                  Abrir por SSH
                </button>
              )}
              <button type="button" className="primary" autoFocus onClick={retry}>
                Tentar de novo
              </button>
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
}

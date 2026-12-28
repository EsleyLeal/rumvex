import { useCallback, useContext, useEffect, useRef, useState } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { SearchAddon, type ISearchOptions } from "@xterm/addon-search";
import "@xterm/xterm/css/xterm.css";

import { resizeSession, writeSession, type SessionError, type SessionId } from "../../ipc/session";
import type { TerminalDriver, TerminalHandle } from "./handle";
import { createInputQueue, type InputQueue } from "./inputQueue";
import { registerMacHover } from "./macHover";
import { registerIpHover } from "./ipHover";
import { AsPopover, HostPopover } from "./HostPopover";
import { registerAsHover } from "./asHover";
import { asnInfo, ipv4Info } from "./numberInfo";
import { SessionLinksContext } from "./sessionLinks";
import { CommandPalette } from "../commands/CommandPalette";
import {
  identifyVendor,
  rememberedVendor,
  rememberVendor,
  type Identified,
} from "../commands/identify";
import {
  hiddenChars,
  pasteLines,
  pasteRunsCommand,
  rightClickPasteAsks,
  stripHidden,
  tabCount,
} from "./paste";
import { confirmPasteEnabled } from "./pastePref";
import { Modal } from "../../shared/Modal";
import { MacPopover } from "./MacPopover";
import { hardenParser, hardenedOptions, safeNotice } from "./terminalSecurity";
import { isTerminalReply } from "./replies";
import { Highlighter } from "./highlight";
import { highlightEnabled } from "./highlightPref";
import { themeOptions } from "./themes";
import { currentTheme, onThemeChange } from "./themePref";
import { MAX_SEARCH, SearchBar, type SearchResults } from "./SearchBar";
import { zoomedFont, zoomStep } from "./zoom";

/** Cores da busca (o addon exige #RRGGBB). */
const SEARCH_DECORATIONS: ISearchOptions["decorations"] = {
  matchBackground: "#4d3d00",
  matchBorder: "#d29922",
  matchOverviewRuler: "#d29922",
  activeMatchBackground: "#9e6a03",
  activeMatchBorder: "#f0b72f",
  activeMatchColorOverviewRuler: "#f0b72f",
};

interface TerminalViewProps {
  /** Liga o terminal a uma sessão. Lido só na montagem. */
  driver: TerminalDriver;
  /**
   * Guarda o que for digitado antes de a sessão existir (shell local: o ConPTY espera a
   * resposta do xterm ao abrir). No SSH é `false`: nada digitado fora da sessão vai para o
   * equipamento depois.
   */
  bufferInput: boolean;
  /** Aba visível. Abas escondidas continuam montadas (a sessão não cai). */
  active: boolean;
  /** Pegar o foco ao ficar visível. `false` enquanto um diálogo da aba está aberto. */
  takeFocus?: boolean;
  /** Sessão com equipamento (SSH/Telnet): pode receber o destaque de cores. Lido na montagem. */
  highlight?: boolean;
  /** Equipamento salvo desta aba, para lembrar o fabricante escolhido. */
  hostId?: number | null;
}

function messageOf(error: unknown): string {
  return (error as Partial<SessionError> | null)?.message ?? String(error);
}

/** Um terminal xterm.js. Quem decide a sessão é o `driver`. Desmontar encerra a sessão. */
export function TerminalView({
  driver,
  bufferInput,
  active,
  takeFocus = true,
  highlight = false,
  hostId = null,
}: TerminalViewProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<Terminal | null>(null);
  const fitRef = useRef<FitAddon | null>(null);
  const searchRef = useRef<SearchAddon | null>(null);
  /** Barra de busca aberta (Ctrl+F) e o resultado atual. */
  const [searching, setSearching] = useState(false);
  /** PROTÓTIPO: biblioteca de comandos aberta, com o fabricante reconhecido ao abrir. */
  const [palette, setPalette] = useState<{ found: Identified | null } | null>(null);
  const vendorRef = useRef<() => string | null>(() => null);
  const [results, setResults] = useState<SearchResults | null>(null);
  /** Fonte da aba depois do zoom, mostrada um instante ao mudar. */
  const [zoomLabel, setZoomLabel] = useState<number | null>(null);
  // Lidos só na montagem: o terminal e a sessão vivem enquanto a aba existir.
  const driverRef = useRef(driver);
  const bufferRef = useRef(bufferInput);
  const highlightRef = useRef(highlight);
  /** Abre a biblioteca com o fabricante da aba (pelo destaque ou pelo prompt da linha atual). */
  const openPalette = useCallback(() => {
    const term = termRef.current;
    let line = "";
    let screen = "";
    if (term) {
      const buffer = term.buffer.active;
      line = buffer.getLine(buffer.baseY + buffer.cursorY)?.translateToString(true) ?? "";
      // Aviso de entrada (começo) e saída recente (fim): é onde o sistema se apresenta.
      const lines: string[] = [];
      for (let i = 0; i < buffer.length; i++) {
        if (i === 80) i = Math.max(i, buffer.length - 400);
        lines.push(buffer.getLine(i)?.translateToString(true) ?? "");
      }
      screen = lines.join("\n");
    }
    const found = identifyVendor(vendorRef.current(), line, screen);
    const saved = rememberedVendor(hostId);
    // A escolha do usuário vence o palpite, não a certeza.
    setPalette({
      found: saved && !found?.sure ? { vendor: saved, sure: false, remembered: true } : found,
    });
  }, [hostId]);
  const openPaletteRef = useRef(openPalette);
  /** MAC sob o mouse (balão com o fabricante). */
  const [macHover, setMacHover] = useState<{ mac: string; x: number; y: number } | null>(null);
  const closeTimer = useRef<number | null>(null);
  // Aba escondida: o balão some e não volta velho quando ela reaparece (ajuste durante a
  // renderização, como recomenda o React, em vez de efeito).
  /** Colagem de várias linhas esperando confirmação (botão direito). */
  /** Texto da confirmação de colar (editável na caixa; vai exatamente o que estiver nela). */
  const [pasting, setPasting] = useState<string | null>(null);
  /** IP de sessão salva sob o mouse (balão com o nome; duplo clique abre). */
  const [ipHover, setIpHover] = useState<{ ip: string; x: number; y: number } | null>(null);
  /** AS especial sob o mouse (privado, documentação, reservado). */
  const [asHover, setAsHover] = useState<{ asn: number; x: number; y: number } | null>(null);
  const asHoverInfo = asHover ? asnInfo(asHover.asn) : null;
  const sessionLinks = useContext(SessionLinksContext);
  const linksRef = useRef(sessionLinks);
  useEffect(() => {
    linksRef.current = sessionLinks;
  }, [sessionLinks]);
  const [wasActive, setWasActive] = useState(active);
  if (active !== wasActive) {
    setWasActive(active);
    if (!active) {
      setMacHover(null);
      setIpHover(null);
      setAsHover(null);
    }
  }
  const keepMacHover = useCallback(() => {
    if (closeTimer.current !== null) window.clearTimeout(closeTimer.current);
    closeTimer.current = null;
  }, []);
  // Espera um pouco antes de fechar: dá tempo de levar o mouse até os botões do balão.
  const closeMacHover = useCallback(() => {
    keepMacHover();
    closeTimer.current = window.setTimeout(() => setMacHover(null), 300);
  }, [keepMacHover]);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;

    const term = new Terminal({
      cursorBlink: true,
      ...themeOptions(currentTheme()),
      // Config inteira de um PE cabe no histórico (e na busca).
      scrollback: 30_000,
      // Destaques da busca (Ctrl+F) usam a API de decorações, ainda "proposta" no xterm 6. Só o
      // nosso código chama essa API: nada vindo do equipamento a usa.
      allowProposedApi: true,
      // Ajusta o reflow ao comportamento do ConPTY.
      windowsPty: { backend: "conpty" },
      // Segurança: links nunca abrem e nada vai para o console (ver terminalSecurity.ts).
      ...hardenedOptions,
    });
    // Segurança: ignora hyperlinks (OSC 8) e escrita no clipboard (OSC 52) vindos da saída.
    hardenParser(term);

    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(host);
    // A margem em volta do texto fica da cor do tema.
    host.style.background = currentTheme().background;
    try {
      const webgl = new WebglAddon();
      // GPU perdeu o contexto: volta para o renderizador padrão (DOM).
      webgl.onContextLoss(() => webgl.dispose());
      term.loadAddon(webgl);
    } catch {
      // Sem WebGL: segue com o renderizador padrão.
    }
    // Busca só de texto puro (nunca regex digitada: não trava a tela com expressão ruim).
    const search = new SearchAddon({ highlightLimit: 1000 });
    term.loadAddon(search);
    const searchSub = search.onDidChangeResults(({ resultIndex, resultCount }) =>
      setResults({ index: resultIndex, count: resultCount }),
    );
    fit.fit();
    termRef.current = term;
    fitRef.current = fit;
    searchRef.current = search;

    // Zoom da aba: Ctrl + roda do mouse; Ctrl+0 volta ao tamanho do tema. Não é salvo.
    let zoom = 0;
    let zoomTimer: number | null = null;
    const applyZoom = (next: number) => {
      const base = currentTheme().fontSize;
      zoom = next;
      term.options.fontSize = zoomedFont(base, zoom);
      fit.fit();
      setZoomLabel(zoomedFont(base, zoom));
      if (zoomTimer !== null) window.clearTimeout(zoomTimer);
      zoomTimer = window.setTimeout(() => setZoomLabel(null), 900);
    };
    const onWheel = (event: WheelEvent) => {
      if (!event.ctrlKey || event.deltaY === 0) return;
      // Captura antes do xterm: Ctrl + roda não rola a tela nem dá zoom na janela inteira.
      event.preventDefault();
      event.stopPropagation();
      applyZoom(zoomStep(currentTheme().fontSize, zoom, event.deltaY < 0 ? 1 : -1));
    };
    host.addEventListener("wheel", onWheel, { capture: true, passive: false });

    let disposed = false;
    let sessionId: SessionId | null = null;
    const notice = (text: string) => {
      // `safeNotice`: o texto pode vir do backend; não pode virar sequência de escape.
      // Saída que estava esperando o resto da linha sai antes do aviso, na ordem certa.
      flushHeld();
      if (!disposed) term.write(`\r\n\x1b[90m[${safeNotice(text)}]\x1b[0m\r\n`);
    };

    // Fabricante do MAC ao passar o mouse (não é link: clicar não faz nada).
    const macSub = registerMacHover(term, {
      onHover: (mac, x, y) => {
        keepMacHover();
        setMacHover({ mac, x, y });
      },
      onLeave: closeMacHover,
    });

    // IP de sessão salva: nome ao passar o mouse; duplo clique abre a sessão salva. Nada abre
    // com IP que não está salvo, e nada é digitado no equipamento.
    let hoveredIp: string | null = null;
    /** Último clique num IP salvo (o duplo clique confere que foi no IP, e há pouco). */
    let clickedIp: { ip: string; at: number } | null = null;
    const ipSub = registerIpHover(term, {
      onClick: (ip) => {
        clickedIp = { ip, at: Date.now() };
      },
      kind: (ip) => {
        if ((linksRef.current?.find(ip).length ?? 0) > 0) return "saved";
        return ipv4Info(ip) ? "info" : null;
      },
      onHover: (ip, x, y) => {
        hoveredIp = ip;
        setIpHover({ ip, x, y });
      },
      onLeave: () => {
        hoveredIp = null;
        setIpHover(null);
      },
    });
    const onDoubleClick = () => {
      const links = linksRef.current;
      const clicked = clickedIp;
      clickedIp = null;
      // Só abre se o mouse está no IP agora e o clique foi nele (nada de estado velho).
      if (!hoveredIp || !links || !clicked) return;
      if (clicked.ip !== hoveredIp || Date.now() - clicked.at > 1000) return;
      const matches = links.find(hoveredIp);
      if (matches.length === 0) return;
      // A seleção do IP fica (dá para copiar com Ctrl+C na aba nova de volta).
      setIpHover(null);
      links.open(matches.map((m) => m.host));
    };
    host.addEventListener("dblclick", onDoubleClick);

    // AS especial (privado, documentação, reservado): só o balão, sem clique.
    const asSub = registerAsHover(term, {
      onHover: (asn, x, y) => setAsHover({ asn, x, y }),
      onLeave: () => setAsHover(null),
    });

    // Botão direito: com seleção, copia; sem seleção, cola (como PuTTY e Windows Terminal).
    // Várias linhas perguntam antes (configurável): cada linha vira um comando no equipamento.
    const onContextMenu = (event: MouseEvent) => {
      event.preventDefault();
      // Só o botão direito do mouse (a tecla Menu / Shift+F10 também dispara este evento).
      if (event.button !== 2) return;
      if (term.hasSelection()) {
        void navigator.clipboard
          .writeText(term.getSelection())
          .catch(() => notice("não foi possível copiar"));
        term.clearSelection();
        return;
      }
      navigator.clipboard
        .readText()
        .then((text) => {
          if (disposed || !text) return;
          if (rightClickPasteAsks(text, confirmPasteEnabled())) {
            setPasting(text);
          } else term.paste(text);
        })
        .catch(() => notice("não foi possível ler a área de transferência"));
    };
    host.addEventListener("contextmenu", onContextMenu);

    // Ctrl+C com texto selecionado copia (como no Windows Terminal); sem seleção, continua
    // mandando ^C ao equipamento (interromper ping/traceroute).
    term.attachCustomKeyEventHandler((event) => {
      const ctrlOnly = event.ctrlKey && !event.altKey && !event.metaKey;
      const key = event.key.toLowerCase();
      // Ctrl+Shift+6: interrompe ping/traceroute no Cisco (manda 0x1E). Pela tecla física: no
      // ABNT2, Shift+6 é o trema (tecla morta) e o terminal não mandaria nada.
      if (ctrlOnly && event.shiftKey && event.code === "Digit6") {
        event.preventDefault();
        if (event.type === "keydown") term.input("\x1e");
        return false;
      }
      // Ctrl+Shift+K: biblioteca de comandos (só abas de equipamento). Não vai ao equipamento.
      if (ctrlOnly && event.shiftKey && key === "k" && highlightRef.current) {
        event.preventDefault();
        if (event.type === "keydown") openPaletteRef.current();
        return false;
      }
      // Ctrl+F (ou Ctrl+Shift+F): busca no terminal; não vai ao equipamento.
      if (ctrlOnly && key === "f") {
        event.preventDefault();
        if (event.type === "keydown") setSearching(true);
        return false;
      }
      if (ctrlOnly && !event.shiftKey && key === "0") {
        event.preventDefault();
        if (event.type === "keydown") applyZoom(0);
        return false;
      }
      // Ctrl+V (ou Ctrl+Shift+V): cola direto, sem perguntar (gesto intencional). O xterm
      // mandaria ^V ao equipamento; aqui lemos a área de transferência nós mesmos.
      if (ctrlOnly && key === "v") {
        event.preventDefault();
        if (event.type === "keydown") {
          navigator.clipboard
            .readText()
            .then((text) => {
              if (disposed || !text) return;
              // Invisíveis/controle (ex.: ESC que escapa do bracketed paste): mostra antes.
              if (hiddenChars(text) > 0) setPasting(text);
              else term.paste(text);
            })
            .catch(() => notice("não foi possível ler a área de transferência"));
        }
        return false; // não manda ^V
      }
      const ctrlC =
        event.type === "keydown" &&
        event.ctrlKey &&
        !event.altKey &&
        !event.metaKey &&
        event.key.toLowerCase() === "c";
      if (ctrlC && term.hasSelection()) {
        void navigator.clipboard
          .writeText(term.getSelection())
          .catch(() => notice("não foi possível copiar"));
        term.clearSelection();
        return false; // não manda ^C
      }
      return true;
    });

    const newQueue = (): InputQueue =>
      createInputQueue({
        write: writeSession,
        onError: (error) => notice(`falha ao enviar: ${messageOf(error)}`),
      });
    let input = newQueue();
    let typed = 0;
    // Tudo que o xterm gera (teclas, colagem, respostas a pedidos do shell) vai para a fila.
    const dataSub = term.onData((data) => {
      // Resposta automática a uma pergunta do equipamento não é o usuário digitando.
      if (!isTerminalReply(data)) typed++;
      if (sessionId !== null || bufferRef.current) input.send(data);
    });
    const resizeSub = term.onResize(({ cols, rows }) => {
      if (sessionId !== null) void resizeSession(sessionId, cols, rows).catch(() => undefined);
    });

    // Destaque de cores (só abas de equipamento): a saída vira texto aqui e passa pelo destaque.
    // O fim de um pedaço que pode ser metade de uma palavra espera um pouco o próximo.
    const decoder = new TextDecoder();
    const highlighter = new Highlighter();
    vendorRef.current = () => {
      const id = highlighter.profileId;
      return id === "global" ? null : id;
    };
    let flushTimer: number | null = null;
    const flushHeld = () => {
      if (flushTimer !== null) window.clearTimeout(flushTimer);
      flushTimer = null;
      if (!disposed && highlighter.pending) term.write(highlighter.flush());
    };
    const writeOutput = (bytes: Uint8Array) => {
      if (!highlightRef.current) {
        term.write(bytes);
        return;
      }
      const text = decoder.decode(bytes, { stream: true });
      if (!highlightEnabled()) {
        flushHeld();
        term.write(text);
        return;
      }
      term.write(highlighter.push(text));
      if (highlighter.pending && flushTimer === null) {
        flushTimer = window.setTimeout(flushHeld, 25);
      }
    };

    /** Quem pediu cópia da saída (ex.: backup). */
    const outputListeners = new Set<(bytes: Uint8Array) => void>();

    const handle: TerminalHandle = {
      inputCount: () => typed,
      size: () => ({ cols: term.cols, rows: term.rows }),
      write: (bytes) => {
        if (disposed) return;
        writeOutput(bytes);
        for (const listener of outputListeners) listener(bytes);
      },
      send: (text) => {
        if (disposed || sessionId === null) return Promise.reject(new Error("sem sessão"));
        input.send(text);
        return Promise.resolve();
      },
      onOutput: (listener) => {
        outputListeners.add(listener);
        return () => outputListeners.delete(listener);
      },
      vendor: () => {
        const id = highlighter.profileId;
        return id === "global" ? null : id;
      },

      notice,
      attach: (id) => {
        if (disposed) return;
        sessionId = id;
        input.setSession(id);
        // O tamanho pode ter mudado enquanto a sessão abria.
        void resizeSession(id, term.cols, term.rows).catch(() => undefined);
      },
      detach: () => {
        flushHeld();
        if (sessionId === null) return;
        sessionId = null;
        input.dispose();
        input = newQueue();
      },
      focus: () => {
        if (!disposed) term.focus();
      },
      currentLine: () =>
        new Promise<string>((resolve) => {
          if (disposed) return resolve("");
          // "Password:" pode estar esperando o próximo pedaço do destaque: solta antes de ler.
          flushHeld();
          // O xterm desenha a saída aos poucos: lê depois de a fila esvaziar.
          term.write("", () => {
            const buffer = term.buffer.active;
            resolve(
              disposed
                ? ""
                : (buffer.getLine(buffer.baseY + buffer.cursorY)?.translateToString(true) ?? ""),
            );
          });
        }),
    };
    const stop = driverRef.current(handle);

    // Trocou o tema: cores e fonte mudam na hora (a fonte muda o tamanho das letras: reajusta).
    const stopTheme = onThemeChange((theme) => {
      if (disposed) return;
      term.options = themeOptions(theme);
      host.style.background = theme.background;
      // O zoom da aba continua valendo sobre o tamanho do tema novo.
      term.options.fontSize = zoomedFont(theme.fontSize, zoom);
      fit.fit();
    });

    const observer = new ResizeObserver(() => {
      // Aba escondida tem tamanho 0: o fit não muda nada nesse caso.
      fit.fit();
    });
    observer.observe(host);

    return () => {
      stop();
      outputListeners.clear();
      if (flushTimer !== null) window.clearTimeout(flushTimer);
      if (zoomTimer !== null) window.clearTimeout(zoomTimer);
      host.removeEventListener("wheel", onWheel, { capture: true });
      searchSub.dispose();
      searchRef.current = null;
      stopTheme();
      disposed = true;
      observer.disconnect();
      dataSub.dispose();
      macSub.dispose();
      ipSub.dispose();
      asSub.dispose();
      host.removeEventListener("dblclick", onDoubleClick);
      host.removeEventListener("contextmenu", onContextMenu);
      keepMacHover();
      resizeSub.dispose();
      input.dispose();
      termRef.current = null;
      fitRef.current = null;
      term.dispose();
    };
  }, [keepMacHover, closeMacHover]);

  useEffect(() => {
    if (!active) {
      keepMacHover();
      return;
    }
    fitRef.current?.fit();
    if (takeFocus) termRef.current?.focus();
  }, [active, takeFocus, keepMacHover]);

  const find = useCallback((text: string, forward: boolean, caseSensitive: boolean) => {
    const search = searchRef.current;
    if (!search) return;
    const term = text.slice(0, MAX_SEARCH);
    if (!term) {
      search.clearDecorations();
      setResults(null);
      return;
    }
    const options: ISearchOptions = {
      caseSensitive,
      regex: false,
      incremental: forward,
      decorations: SEARCH_DECORATIONS,
    };
    try {
      const found = forward ? search.findNext(term, options) : search.findPrevious(term, options);
      if (!found) setResults({ index: -1, count: 0 });
    } catch {
      // Sem destaques (ex.: API indisponível): busca simples, sem contagem.
      const plain = { caseSensitive, regex: false };
      const found = forward ? search.findNext(term, plain) : search.findPrevious(term, plain);
      setResults(found ? null : { index: -1, count: 0 });
    }
  }, []);

  const finishPaste = useCallback(
    (paste: boolean) => {
      // Fora do setState: no modo estrito do React, o updater roda duas vezes.
      if (paste && pasting) termRef.current?.paste(pasting);
      setPasting(null);
      termRef.current?.focus();
    },
    [pasting],
  );

  const closeSearch = useCallback(() => {
    searchRef.current?.clearDecorations();
    termRef.current?.clearSelection();
    setSearching(false);
    setResults(null);
    termRef.current?.focus();
  }, []);

  return (
    <>
      <div ref={hostRef} className={active ? "terminal" : "terminal hidden"} />
      {active && searching && <SearchBar results={results} onFind={find} onClose={closeSearch} />}
      {active && zoomLabel !== null && (
        <div className="terminal-zoom" aria-live="polite">
          {zoomLabel} px
        </div>
      )}
      {active && pasting !== null && (
        <Modal title="Colar no equipamento" scope="pane" onCancel={() => finishPaste(false)}>
          <PasteConfirm text={pasting} onChange={setPasting} onFinish={finishPaste} />
        </Modal>
      )}
      {active && highlight && !palette && (
        <button
          type="button"
          className="command-library-button"
          title="Biblioteca de comandos (Ctrl+Shift+K)"
          onClick={openPalette}
        >
          Comandos
        </button>
      )}
      {active && palette && (
        <CommandPalette
          detected={palette.found}
          onInsert={(command, vendor) => {
            if (!palette.found?.sure) rememberVendor(hostId, vendor);
            // Sem Enter: o analista confere e executa.
            termRef.current?.paste(command);
            setPalette(null);
            termRef.current?.focus();
          }}
          onClose={() => {
            setPalette(null);
            termRef.current?.focus();
          }}
        />
      )}
      {active && asHover && asHoverInfo && (
        <AsPopover asn={asHover.asn} info={asHoverInfo} x={asHover.x} y={asHover.y} />
      )}
      {active && ipHover && (
        <HostPopover
          ip={ipHover.ip}
          matches={sessionLinks?.find(ipHover.ip) ?? []}
          info={ipv4Info(ipHover.ip)}
          x={ipHover.x}
          y={ipHover.y}
        />
      )}
      {active && macHover && (
        <MacPopover
          key={macHover.mac}
          mac={macHover.mac}
          x={macHover.x}
          y={macHover.y}
          onMouseEnter={keepMacHover}
          onMouseLeave={closeMacHover}
        />
      )}
    </>
  );
}

/** Corpo da confirmação de colar: o texto inteiro, editável, com a contagem de comandos. */
function PasteConfirm({
  text,
  onChange,
  onFinish,
}: {
  text: string;
  onChange: (text: string) => void;
  onFinish: (paste: boolean) => void;
}) {
  const lines = text === "" ? [] : pasteLines(text);
  const runs = pasteRunsCommand(text);
  const hidden = hiddenChars(text);
  const tabs = tabCount(text);
  const count = lines.length;
  return (
    <div className="form">
      <p>
        {!runs ? (
          <>Colar sem Enter: o texto fica na linha de comando, sem executar.</>
        ) : count === 1 ? (
          <>
            Colar <strong>1 linha</strong>? O texto termina com Enter: o comando será executado no
            equipamento.
          </>
        ) : (
          <>
            Colar <strong>{count} linhas</strong>? Cada linha vira um comando no equipamento.
          </>
        )}{" "}
        Dá para corrigir o texto abaixo antes de colar.
      </p>
      <textarea
        className="paste-edit"
        value={text}
        rows={Math.min(Math.max(count, 3), 14)}
        wrap="off"
        spellCheck={false}
        autoComplete="off"
        aria-label="Texto a colar"
        onChange={(e) => onChange(e.target.value)}
      />
      {hidden > 0 && (
        <p className="warning">
          O texto tem {hidden} {hidden === 1 ? "caractere invisível" : "caracteres invisíveis"} ou
          de controle, que podem disfarçar um comando.{" "}
          <button type="button" onClick={() => onChange(stripHidden(text))}>
            Remover
          </button>
        </p>
      )}
      {tabs > 0 && (
        <p className="warning">
          O texto tem {tabs} Tab: no equipamento o Tab completa o comando (ex.: “rel” vira
          “reload”).{" "}
          <button type="button" onClick={() => onChange(text.replace(/\t/g, " "))}>
            Trocar por espaço
          </button>
        </p>
      )}
      <p className="muted small">
        Para não perguntar mais: ⚙ Configurações → Terminal. O Ctrl+V cola sem perguntar.
      </p>
      <div className="actions">
        <button type="button" autoFocus onClick={() => onFinish(false)}>
          Cancelar
        </button>
        <button
          type="button"
          className="primary"
          disabled={text === ""}
          onClick={() => onFinish(true)}
        >
          {!runs || count <= 1 ? "Colar" : `Colar ${count} linhas`}
        </button>
      </div>
    </div>
  );
}

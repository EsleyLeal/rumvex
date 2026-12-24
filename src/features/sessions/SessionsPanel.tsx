import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type DragEvent,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
  type RefObject,
} from "react";

import { forgetVendor } from "../commands/identify";
import { isCommandError } from "../../ipc/error";
import {
  createFolder,
  deleteFolder,
  deleteHost,
  addPublicRouters,
  addShortcut,
  removeShortcut,
  reorderTree,
  type OrderItem,
  exportHosts,
  MAX_SESSIONS_FILE_BYTES,
  openHostsFile,
  forgetHostKey,
  importHosts,
  moveHost,
  previewHostsImport,
  renameFolder,
  setHostCredential,
  setHostDescription,
  setHostLegacyAlgorithms,
  type HostInfo,
  type SessionsTree,
} from "../../ipc/hosts";
import { FormModal, type FormField } from "../../shared/FormModal";
import { Modal } from "../../shared/Modal";
import { formatTarget } from "../ssh/target";
import { HostMenu } from "./HostMenu";
import { decodeCsv, MAX_IMPORT_BYTES } from "./importCsv";
import { filePasswordProblem, MIN_FILE_PASSWORD } from "./CredentialsTransfer";
import { isMobaFile, mobaSummary, mobaToCsv, type MobaConversion } from "./importMoba";
import { ImportPreview } from "./ImportPreview";
import { readPref, writePref } from "./panelPrefs";
import {
  buildTree,
  countHosts,
  filterTree,
  folderPaths,
  hostLabel,
  recentHosts,
  timeAgo,
  widestHost,
  type FolderNode,
} from "./tree";
import { sessionKey } from "../tabs/tabsReducer";

/** Item arrastável: pastas reordenam entre pastas; hosts e atalhos, entre si. */
interface DragItem {
  /** Pasta onde o item está (`null` = raiz). */
  parent: number | null;
  group: "folder" | "item";
  kind: OrderItem["kind"];
  id: number;
}

type DropWhere = "before" | "after" | "into";

/** Tipo do arrastar da árvore: o que não tem esta marca veio de fora e é bloqueado. */
export const TREE_DRAG_TYPE = "application/x-rumvex-tree";

const dragKey = (item: DragItem) => `${item.kind}:${item.id}:${item.parent ?? "raiz"}`;

type Selection =
  | { kind: "folder"; id: number }
  | { kind: "host"; id: number }
  /** Atalho do host `id` na pasta `folderId`. */
  | { kind: "shortcut"; id: number; folderId: number };

/** Um diálogo da árvore: o que mostrar e o que fazer ao confirmar. */
interface PanelDialog {
  title: string;
  message?: ReactNode;
  fields?: FormField[];
  submitLabel: string;
  danger?: boolean;
  run: (values: Record<string, string>) => Promise<void>;
}

interface SessionsPanelProps {
  tree: SessionsTree | null;
  /** Erro ao carregar a árvore (ex.: banco indisponível). */
  loadError: string | null;
  onOpenHost: (host: HostInfo) => void;
  /** Abrir o host numa janela nova (outro monitor). */
  onOpenWindow?: (host: HostInfo) => void;
  /** Histórico de sessão do host (menu do botão direito). */
  onHistory: (host: HostInfo) => void;
  /** Algo mudou no banco: recarregar a árvore. */
  onChanged: () => void;
  /** Conexões com aba aberta (e a da aba ativa): a árvore marca onde você está. */
  openSessions?: { keys: ReadonlySet<string>; active: string | null };
  /** Largura escolhida arrastando a borda; `null` = automática (nome mais comprido). */
  width?: number | null;
  /** O `<aside>`, para a borda arrastável medir a posição. */
  panelRef?: RefObject<HTMLElement | null>;
}

const messageOf = (error: unknown) => (isCommandError(error) ? error.message : "erro inesperado");

/** Quantos hosts aparecem em "Recentes". */
const RECENTS = 5;

/** Id do grupo "Novos acessos" no conjunto de pastas abertas (pastas reais têm id positivo). */
const LOOSE_GROUP = -1;
const LOOSE_GROUP_NAME = "Novos acessos";

const plural = (n: number, um: string, varios: string) => `${n} ${n === 1 ? um : varios}`;

/** Árvore lateral de pastas e hosts salvos, com as ações do item selecionado. */
const NO_SESSIONS = { keys: new Set<string>(), active: null };

export function SessionsPanel({
  tree,
  loadError,
  onOpenHost,
  onOpenWindow,
  onHistory,
  onChanged,
  openSessions = NO_SESSIONS,
  width = null,
  panelRef,
}: SessionsPanelProps) {
  const [selected, setSelected] = useState<Selection | null>(null);
  /** Pastas abertas. Começa tudo fechado. */
  const [expanded, setExpanded] = useState<Set<number>>(() => new Set());
  /** Item sendo arrastado e onde ele cairia. */
  const dragging = useRef<DragItem | null>(null);
  const [drop, setDrop] = useState<{ key: string; where: DropWhere } | null>(null);
  const [search, setSearch] = useState("");
  /** Clique direito num host. */
  const [menu, setMenu] = useState<{ host: HostInfo; x: number; y: number } | null>(null);
  const closeMenu = useCallback(() => setMenu(null), []);
  const [dialog, setDialog] = useState<PanelDialog | null>(null);
  const [dialogError, setDialogError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** Aviso simples, sem ação (ex.: pasta que não está vazia). */
  const [notice, setNotice] = useState<{ title: string; message: ReactNode } | null>(null);
  const [hideRecents, setHideRecents] = useState(() => readPref("hideRecents"));
  /** Relógio do "há 5 min". */
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 60_000);
    return () => clearInterval(timer);
  }, []);
  const recents = useMemo(() => (tree ? recentHosts(tree, RECENTS) : []), [tree]);
  const importInput = useRef<HTMLInputElement>(null);

  const fullView = useMemo(() => (tree ? buildTree(tree) : null), [tree]);
  const widest = useMemo(() => (fullView ? widestHost(fullView) : null), [fullView]);
  const searching = search.trim() !== "";
  const view = useMemo(() => (fullView ? filterTree(fullView, search) : null), [fullView, search]);

  const open = (next: PanelDialog) => {
    setDialogError(null);
    setDialog(next);
  };

  const submit = (values: Record<string, string>) => {
    if (!dialog || busy) return;
    setBusy(true);
    dialog
      .run(values)
      .then(() => {
        // A ação pode ter aberto o próximo passo (ex.: senha do arquivo → prévia): só fecha
        // se o diálogo ainda for o mesmo.
        setDialog((current) => (current === dialog ? null : current));
        onChanged();
      })
      .catch((error: unknown) => setDialogError(messageOf(error)))
      .finally(() => setBusy(false));
  };

  const isSelected = (kind: Selection["kind"], id: number, folderId?: number) =>
    selected?.kind === kind &&
    selected.id === id &&
    (selected.kind !== "shortcut" || selected.folderId === folderId);

  const toggle = (id: number) => {
    const next = new Set(expanded);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    setExpanded(next);
  };

  const hostKeyDown = (event: KeyboardEvent, host: HostInfo) => {
    if (event.key === "Enter") {
      event.preventDefault();
      onOpenHost(host);
    }
  };

  const renameFolderDialog = (id: number, name: string) =>
    open({
      title: "Renomear pasta",
      fields: [{ name: "name", label: "Nome", type: "text", initial: name }],
      submitLabel: "Salvar",
      run: ({ name: next }) => renameFolder(id, (next ?? "").trim()),
    });

  // ------------------------------------------------------------- arrastar

  /** Onde soltar: antes/depois do item (reordenar) ou dentro da pasta (mover host). */
  const dropClass = (key: string) => (drop?.key === key ? ` drop-${drop.where}` : "");

  /**
   * Arrastar e soltar: reordena entre irmãos (pastas com pastas; hosts e atalhos juntos) e, se
   * um host for solto no meio de outra pasta, move para ela. Desligado durante a busca.
   */
  const dragProps = (item: DragItem, siblings: DragItem[]) => {
    if (searching) return {};
    const key = dragKey(item);
    return {
      draggable: true,
      onDragStart: (event: DragEvent) => {
        dragging.current = item;
        event.dataTransfer.effectAllowed = "move";
        event.dataTransfer.setData(TREE_DRAG_TYPE, "1");
      },
      onDragEnd: () => {
        dragging.current = null;
        setDrop(null);
      },
      onDragOver: (event: DragEvent<HTMLElement>) => {
        const from = dragging.current;
        if (!from || dragKey(from) === key) return;
        const sameList = from.parent === item.parent && from.group === item.group;
        const into = item.kind === "folder" && from.kind === "host" && from.parent !== item.id;
        if (!sameList && !into) return;
        event.preventDefault();
        const rect = event.currentTarget.getBoundingClientRect();
        const y = (event.clientY - rect.top) / rect.height;
        const where: DropWhere =
          into && (!sameList || (y > 0.25 && y < 0.75)) ? "into" : y < 0.5 ? "before" : "after";
        if (drop?.key !== key || drop.where !== where) setDrop({ key, where });
      },
      onDrop: (event: DragEvent) => {
        event.preventDefault();
        const from = dragging.current;
        const where = drop?.key === key ? drop.where : null;
        dragging.current = null;
        setDrop(null);
        if (from && where) void finishDrop(from, item, where, siblings);
      },
    };
  };

  const finishDrop = async (
    from: DragItem,
    target: DragItem,
    where: DropWhere,
    siblings: DragItem[],
  ) => {
    try {
      if (where === "into") {
        await moveHost(from.id, target.id);
        setExpanded((current) => new Set(current).add(target.id));
      } else {
        const rest = siblings.filter((s) => dragKey(s) !== dragKey(from));
        const at = rest.findIndex((s) => dragKey(s) === dragKey(target));
        if (at < 0) return;
        rest.splice(where === "before" ? at : at + 1, 0, from);
        await reorderTree(
          from.parent,
          rest.map((s) => ({ kind: s.kind, id: s.id })),
        );
      }
      onChanged();
    } catch (error: unknown) {
      setNotice({ title: "Não deu para mover", message: messageOf(error) });
    }
  };

  // ------------------------------------------------------------- linhas

  /** Marca da sessão aberta: ` is-open` (tem aba) e ` is-current` (é a aba ativa). */
  const openClass = (host: HostInfo) => {
    const key = sessionKey(host.protocol, host.address, host.port);
    if (key === openSessions.active) return " is-open is-current";
    return openSessions.keys.has(key) ? " is-open" : "";
  };
  /** A pasta (ou uma subpasta) tem host com aba aberta: aparece mesmo fechada. */
  const folderOpenClass = (node: FolderNode): string => {
    const hasOpen = (n: FolderNode): boolean =>
      n.items.some((item) => openClass(item.host) !== "") || n.folders.some(hasOpen);
    return openSessions.keys.size > 0 && hasOpen(node) ? " has-open" : "";
  };

  const openMenu = (event: MouseEvent, host: HostInfo) => {
    event.preventDefault();
    setMenu({ host, x: event.clientX, y: event.clientY });
  };

  const renderHost = (
    host: HostInfo,
    depth: number,
    note?: string,
    drag?: { item: DragItem; siblings: DragItem[] },
  ) => (
    <button
      key={`h${host.id}`}
      type="button"
      role="treeitem"
      aria-selected={isSelected("host", host.id)}
      className={
        (isSelected("host", host.id) ? "tree-row selected" : "tree-row") +
        openClass(host) +
        (drag ? dropClass(dragKey(drag.item)) : "")
      }
      style={{ paddingLeft: 8 + depth * 14 }}
      title={
        host.previousDescription
          ? `${hostLabel(host)}\nantes: ${host.previousDescription}`
          : hostLabel(host)
      }
      onClick={() => setSelected({ kind: "host", id: host.id })}
      onDoubleClick={() => onOpenHost(host)}
      onContextMenu={(event) => openMenu(event, host)}
      onKeyDown={(event) => hostKeyDown(event, host)}
      {...(drag ? dragProps(drag.item, drag.siblings) : {})}
    >
      <span className="tree-icon">▣</span>
      <span className="tree-label">
        {hostLabel(host)}
        {searching && host.previousDescription && (
          <span className="muted"> (antes: {host.previousDescription})</span>
        )}
      </span>
      {note && <span className="muted small tree-note">{note}</span>}
      {host.protocol === "telnet" && <span className="badge-telnet">telnet</span>}
      {host.legacyAlgorithms && <span className="badge-legacy">legado</span>}
    </button>
  );

  const renderFolder = (node: FolderNode, depth: number, siblings: DragItem[]) => {
    const { folder } = node;
    // Na busca, tudo o que sobrou aparece aberto; ao limpar, volta como estava.
    const isOpen = searching || expanded.has(folder.id);
    const me: DragItem = {
      parent: folder.parentId,
      group: "folder",
      kind: "folder",
      id: folder.id,
    };
    const childFolders: DragItem[] = node.folders.map((child) => ({
      parent: folder.id,
      group: "folder",
      kind: "folder",
      id: child.folder.id,
    }));
    const childItems: DragItem[] = node.items.map((item) => ({
      parent: folder.id,
      group: "item",
      kind: item.kind,
      id: item.host.id,
    }));
    return (
      <div key={`f${folder.id}`} role="group">
        <button
          type="button"
          role="treeitem"
          aria-expanded={isOpen}
          aria-selected={isSelected("folder", folder.id)}
          className={
            (isSelected("folder", folder.id) ? "tree-row selected" : "tree-row") +
            folderOpenClass(node) +
            dropClass(dragKey(me))
          }
          style={{ paddingLeft: 8 + depth * 14 }}
          title="F2 renomeia · arraste para mudar a ordem"
          onClick={() => {
            setSelected({ kind: "folder", id: folder.id });
            if (!searching) toggle(folder.id);
          }}
          onKeyDown={(event) => {
            if (event.key === "F2") {
              event.preventDefault();
              renameFolderDialog(folder.id, folder.name);
            }
          }}
          {...dragProps(me, siblings)}
        >
          <span className="tree-icon">{isOpen ? "▾" : "▸"}</span>
          <span className="tree-label">{folder.name}</span>
        </button>
        {isOpen && (
          <>
            {node.folders.map((child) => renderFolder(child, depth + 1, childFolders))}
            {node.items.map((item, index) => {
              const drag = { item: childItems[index] as DragItem, siblings: childItems };
              return item.kind === "host"
                ? renderHost(item.host, depth + 1, undefined, drag)
                : renderShortcut(item.host, folder.id, depth + 1, drag);
            })}
          </>
        )}
      </div>
    );
  };

  /** Atalho: o mesmo host, mostrado também nesta pasta. */
  const renderShortcut = (
    host: HostInfo,
    folderId: number,
    depth: number,
    drag: { item: DragItem; siblings: DragItem[] },
  ) => {
    const chosen = isSelected("shortcut", host.id, folderId);
    return (
      <button
        key={`s${folderId}-${host.id}`}
        type="button"
        role="treeitem"
        aria-selected={chosen}
        className={
          (chosen ? "tree-row selected" : "tree-row") +
          openClass(host) +
          dropClass(dragKey(drag.item))
        }
        style={{ paddingLeft: 8 + depth * 14 }}
        title={`${hostLabel(host)}\natalho: o host fica em outra pasta`}
        onClick={() => setSelected({ kind: "shortcut", id: host.id, folderId })}
        onContextMenu={(event) => openMenu(event, host)}
        onDoubleClick={() => onOpenHost(host)}
        onKeyDown={(event) => hostKeyDown(event, host)}
        {...dragProps(drag.item, drag.siblings)}
      >
        <span className="tree-icon" aria-label="atalho">
          ↪
        </span>
        <span className="tree-label">{hostLabel(host)}</span>
        {host.protocol === "telnet" && <span className="badge-telnet">telnet</span>}
      </button>
    );
  };

  /**
   * Hosts fora de pasta (salvos sozinhos ao conectar) num grupo só, fechado: não enchem a
   * árvore. É só na tela; mover para uma pasta continua igual.
   */
  const renderLoose = (hosts: HostInfo[]) => {
    const isOpen = searching || expanded.has(LOOSE_GROUP);
    const siblings: DragItem[] = hosts.map((host) => ({
      parent: null,
      group: "item",
      kind: "host",
      id: host.id,
    }));
    return (
      <div role="group">
        <button
          type="button"
          role="treeitem"
          aria-expanded={isOpen}
          className="tree-row"
          style={{ paddingLeft: 8 }}
          title="Sessões salvas ao conectar e ainda sem pasta. Arraste para a pasta certa."
          onClick={() => {
            setSelected(null);
            if (!searching) toggle(LOOSE_GROUP);
          }}
        >
          <span className="tree-icon">{isOpen ? "▾" : "▸"}</span>
          <span className="tree-label">{LOOSE_GROUP_NAME}</span>
          <span className="muted small tree-note">{hosts.length}</span>
        </button>
        {isOpen &&
          hosts.map((host, index) =>
            renderHost(host, 1, undefined, {
              item: siblings[index] as DragItem,
              siblings,
            }),
          )}
      </div>
    );
  };

  // ------------------------------------------------------------- ações

  /** Cria (ou completa) a pasta TROUBLESHOOTING DESTINO e abre a pasta. */
  const addRouters = async () => {
    try {
      const info = await addPublicRouters();
      onChanged();
      setExpanded((current) => new Set(current).add(info.folderId));
      setNotice({
        title: "TROUBLESHOOTING DESTINO",
        message: (
          <>
            <p>
              {info.created > 0
                ? `${plural(info.created, "roteador público novo", "roteadores públicos novos")} na pasta.`
                : "A pasta já tinha todos os roteadores públicos."}
              {info.shortcuts > 0 &&
                ` ${plural(info.shortcuts, "já salvo ganhou atalho", "já salvos ganharam atalho")}.`}
            </p>
            <p className="muted small">
              São route servers públicos por Telnet: use <code>show ip bgp 192.0.2.0</code> (troque
              pelo destino) para ver como a internet enxerga a rota. Para pôr os roteadores de vocês
              na pasta, selecione o host e use Atalho.
            </p>
          </>
        ),
      });
    } catch (e: unknown) {
      setNotice({ title: "Não deu para criar a pasta", message: messageOf(e) });
    }
  };

  const newFolder = (parentId: number | null) =>
    open({
      title: parentId === null ? "Nova pasta" : "Nova subpasta",
      fields: [{ name: "name", label: "Nome", type: "text" }],
      submitLabel: "Criar",
      run: async ({ name }) => {
        await createFolder((name ?? "").trim(), parentId);
        // Abre a pasta de cima para a nova aparecer.
        if (parentId !== null) setExpanded((current) => new Set(current).add(parentId));
      },
    });

  /** Mostra a prévia do CSV e só importa depois de confirmar. */
  const showImportPreview = async (csv: string, fileName: string, moba: MobaConversion | null) => {
    const preview = await previewHostsImport(csv);
    const message = (
      <ImportPreview
        info={preview}
        extra={moba ? mobaSummary(moba) : undefined}
        lineLabel={moba ? (line) => moba.names.get(line) : undefined}
      />
    );
    if (preview.created === 0) {
      setNotice({ title: "Nada novo para importar", message });
      return;
    }
    open({
      title: `Importar ${fileName}?`,
      message,
      submitLabel: `Importar ${plural(preview.created, "host", "hosts")}`,
      run: async () => {
        await importHosts(csv);
      },
    });
  };

  /**
   * Lê o arquivo escolhido e segue para a prévia: CSV direto; sessões do MobaXterm convertidas
   * para o mesmo CSV; arquivo `.npsess` do Rumvex depois de pedir a senha do arquivo.
   */
  const startImport = async (file: File) => {
    const fail = (message: string) => setNotice({ title: "Não deu para importar", message });
    const sealed = file.name.toLowerCase().endsWith(".npsess");
    if (file.size > (sealed ? MAX_SESSIONS_FILE_BYTES : MAX_IMPORT_BYTES)) {
      fail("O arquivo é grande demais (máximo 1 MB).");
      return;
    }
    try {
      if (sealed) {
        const data = new Uint8Array(await file.arrayBuffer());
        open({
          title: `Abrir ${file.name}`,
          message: (
            <p>
              Arquivo de sessões criptografado. Digite a <strong>senha do arquivo</strong> (quem
              exportou passa a senha).
            </p>
          ),
          fields: [{ name: "password", label: "Senha do arquivo", type: "password" }],
          submitLabel: "Abrir",
          run: async ({ password }) => {
            const csv = await openHostsFile(data, password ?? "");
            await showImportPreview(csv, file.name, null);
          },
        });
        return;
      }
      const text = decodeCsv(await file.arrayBuffer());
      const moba = isMobaFile(file.name) ? mobaToCsv(text) : null;
      await showImportPreview(moba ? moba.csv : text, file.name, moba);
    } catch (error) {
      fail(isCommandError(error) ? error.message : "não foi possível ler o arquivo");
    }
  };

  const startExport = () =>
    open({
      title: "Exportar todas as sessões?",
      message: (
        <div className="import-preview">
          <p>
            Gera um arquivo <strong>criptografado</strong> (.npsess) na pasta{" "}
            <strong>Downloads</strong> com {plural(tree?.hosts.length ?? 0, "sessão", "sessões")}:
            pasta, nome, IP, porta e protocolo. No outro computador, use “Importar” e digite a senha
            do arquivo.
          </p>
          <p>Usuários e senhas não vão: cada pessoa faz o próprio login.</p>
          <p className="warning">
            Passe a senha do arquivo falando, nunca junto com o arquivo. Mínimo de{" "}
            {MIN_FILE_PASSWORD} caracteres.
          </p>
        </div>
      ),
      fields: [
        { name: "password", label: "Senha do arquivo", type: "password" },
        { name: "confirm", label: "Repita a senha", type: "password" },
      ],
      submitLabel: "Exportar",
      run: async ({ password = "", confirm = "" }) => {
        const problem = filePasswordProblem(password, confirm);
        if (problem) throw { kind: "invalidInput", message: problem };
        const { fileName, hosts } = await exportHosts(password);
        setNotice({
          title: "Sessões exportadas",
          message: `${plural(hosts, "sessão", "sessões")} em Downloads\\${fileName}`,
        });
      },
    });

  const folderActions = (id: number) => {
    const folder = tree?.folders.find((f) => f.id === id);
    if (!folder) return null;
    return (
      <>
        <button type="button" onClick={() => newFolder(id)}>
          Nova subpasta
        </button>
        <button
          type="button"
          title="Atalho: F2"
          onClick={() => renameFolderDialog(id, folder.name)}
        >
          Renomear
        </button>
        <button
          type="button"
          onClick={() => {
            const hosts = tree?.hosts.filter((h) => h.folderId === id).length ?? 0;
            const folders = tree?.folders.filter((f) => f.parentId === id).length ?? 0;
            if (hosts + folders > 0) {
              const parts = [
                hosts > 0 && plural(hosts, "host", "hosts"),
                folders > 0 && plural(folders, "subpasta", "subpastas"),
              ].filter(Boolean);
              setNotice({
                title: `A pasta “${folder.name}” não está vazia`,
                message:
                  `Ela tem ${parts.join(" e ")}. Primeiro mova ou apague o que tem dentro ` +
                  "dela; depois dá para apagar a pasta.",
              });
              return;
            }
            open({
              title: `Apagar a pasta “${folder.name}”?`,
              message: (() => {
                const links = tree?.shortcuts.filter((l) => l.folderId === id).length ?? 0;
                return links > 0
                  ? `Ela só tem ${plural(links, "atalho", "atalhos")}: ${links === 1 ? "ele sai" : "eles saem"} junto, e os hosts continuam salvos nas pastas deles.`
                  : "A pasta está vazia.";
              })(),
              submitLabel: "Apagar",
              danger: true,
              run: async () => {
                await deleteFolder(id);
                setSelected(null);
              },
            });
          }}
        >
          Apagar
        </button>
      </>
    );
  };

  const hostActions = (id: number) => {
    const host = tree?.hosts.find((h) => h.id === id);
    if (!host || !tree) return null;
    const isSsh = host.protocol === "ssh";
    const target = formatTarget(host.address, host.port, isSsh ? 22 : 23);
    return (
      <>
        <button type="button" className="primary" onClick={() => onOpenHost(host)}>
          Conectar
        </button>
        {onOpenWindow && (
          <button
            type="button"
            title="Abre numa janela separada (dá para levar a outro monitor)"
            onClick={() => onOpenWindow(host)}
          >
            Nova janela
          </button>
        )}
        <button
          type="button"
          onClick={() =>
            open({
              title: `Nome de ${target}`,
              message:
                "Nome digitado aqui não é trocado pela detecção automática. Deixe vazio para " +
                "voltar a detectar.",
              fields: [
                { name: "name", label: "Nome", type: "text", initial: host.description ?? "" },
              ],
              submitLabel: "Salvar",
              run: ({ name }) => setHostDescription(id, (name ?? "").trim() || null),
            })
          }
        >
          Editar nome
        </button>
        <button
          type="button"
          onClick={() =>
            open({
              title: `Mover ${target}`,
              fields: [
                {
                  name: "folder",
                  label: "Pasta",
                  type: "select",
                  initial: host.folderId === null ? "" : String(host.folderId),
                  options: [
                    { value: "", label: "(sem pasta)" },
                    ...folderPaths(tree).map((f) => ({ value: String(f.id), label: f.path })),
                  ],
                },
              ],
              submitLabel: "Mover",
              run: ({ folder }) => moveHost(id, folder ? Number(folder) : null),
            })
          }
        >
          Mover
        </button>
        <button
          type="button"
          title="Mostra o host também em outra pasta, sem duplicar"
          onClick={() => {
            const others = folderPaths(tree).filter(
              (f) =>
                f.id !== host.folderId &&
                !tree.shortcuts.some((l) => l.hostId === id && l.folderId === f.id),
            );
            if (others.length === 0) {
              setNotice({
                title: "Nenhuma pasta disponível",
                message:
                  "Crie uma pasta antes: o atalho mostra o host numa pasta diferente da dele.",
              });
              return;
            }
            open({
              title: `Atalho de ${target}`,
              message:
                "O host continua na pasta dele e aparece também nesta. Apagar o atalho não apaga o host.",
              fields: [
                {
                  name: "folder",
                  label: "Pasta",
                  type: "select",
                  initial: String(others[0]?.id ?? ""),
                  options: others.map((f) => ({ value: String(f.id), label: f.path })),
                },
              ],
              submitLabel: "Criar atalho",
              run: async ({ folder }) => {
                const folderId = Number(folder);
                await addShortcut(folderId, id);
                setExpanded((current) => new Set(current).add(folderId));
              },
            });
          }}
        >
          Atalho
        </button>
        {/* Só SSH: no Telnet o login é digitado no terminal e não há chave. */}
        {isSsh && (
          <>
            <button
              type="button"
              onClick={() =>
                open({
                  title: `Credencial de ${target}`,
                  fields: [
                    {
                      name: "credential",
                      label: "Credencial",
                      type: "select",
                      initial: host.credentialId === null ? "" : String(host.credentialId),
                      options: [
                        { value: "", label: "(nenhuma: pedir login)" },
                        ...tree.credentials.map((c) => ({
                          value: String(c.id),
                          label: `${c.name} (${c.username})`,
                        })),
                      ],
                    },
                  ],
                  submitLabel: "Salvar",
                  run: ({ credential }) =>
                    setHostCredential(id, credential ? Number(credential) : null),
                })
              }
            >
              Credencial
            </button>
            <button
              type="button"
              onClick={() =>
                host.legacyAlgorithms
                  ? open({
                      title: `Desligar algoritmos legados de ${target}?`,
                      submitLabel: "Desligar",
                      run: () => setHostLegacyAlgorithms(id, false),
                    })
                  : open({
                      title: `Ligar algoritmos legados em ${target}?`,
                      message:
                        "Algoritmos antigos (ex.: SHA-1, diffie-hellman-group1) são fracos. Ligue só " +
                        "para equipamento que não aceita os atuais e não dá para atualizar.",
                      submitLabel: "Ligar",
                      danger: true,
                      run: () => setHostLegacyAlgorithms(id, true),
                    })
              }
            >
              {host.legacyAlgorithms ? "Desligar legado" : "Ligar legado"}
            </button>
            <button
              type="button"
              onClick={() =>
                open({
                  title: `Esquecer a host key de ${target}?`,
                  message:
                    "Faça isso só se confirmou que o equipamento foi trocado ou reinstalado. Na " +
                    "próxima conexão o Rumvex pede o login e mostra a chave nova para você conferir.",
                  submitLabel: "Esquecer",
                  danger: true,
                  run: () => forgetHostKey(host.address, host.port),
                })
              }
            >
              Esquecer host key
            </button>
          </>
        )}
        <button
          type="button"
          onClick={() =>
            open({
              title: `Apagar ${target}?`,
              message:
                (isSsh ? "A credencial e a host key continuam salvas. " : "") +
                "O histórico de sessão guardado deste equipamento é apagado junto.",
              submitLabel: "Apagar",
              danger: true,
              run: async () => {
                await deleteHost(id);
                forgetVendor(id);
                setSelected(null);
              },
            })
          }
        >
          Apagar
        </button>
      </>
    );
  };

  const shortcutActions = (hostId: number, folderId: number) => {
    const host = tree?.hosts.find((h) => h.id === hostId);
    if (!host) return null;
    return (
      <>
        <button type="button" className="primary" onClick={() => onOpenHost(host)}>
          Conectar
        </button>
        <button
          type="button"
          title="Seleciona o host na pasta dele"
          onClick={() => {
            // Abre o caminho até a pasta do host.
            const parents = new Map((tree?.folders ?? []).map((f) => [f.id, f.parentId]));
            setExpanded((current) => {
              const next = new Set(current);
              let at = host.folderId;
              while (at !== null && !next.has(at)) {
                next.add(at);
                at = parents.get(at) ?? null;
              }
              if (host.folderId === null) next.add(LOOSE_GROUP);
              return next;
            });
            setSelected({ kind: "host", id: hostId });
          }}
        >
          Ir para o host
        </button>
        <button
          type="button"
          onClick={() =>
            open({
              title: `Remover o atalho de ${hostLabel(host)}?`,
              message: "Só o atalho sai desta pasta. O host continua salvo na pasta dele.",
              submitLabel: "Remover atalho",
              run: async () => {
                await removeShortcut(folderId, hostId);
                setSelected(null);
              },
            })
          }
        >
          Remover atalho
        </button>
      </>
    );
  };

  const actions =
    selected?.kind === "shortcut"
      ? shortcutActions(selected.id, selected.folderId)
      : selected?.kind === "folder"
        ? folderActions(selected.id)
        : selected?.kind === "host"
          ? hostActions(selected.id)
          : null;

  return (
    <aside
      ref={panelRef}
      className="sessions"
      style={width === null ? undefined : { width, minWidth: 0, maxWidth: "none" }}
    >
      {/* Linha invisível com o host mais comprido: dá ao painel a largura para ler os nomes. */}
      {widest && (
        <div
          className="tree-row sessions-sizer"
          style={{ paddingLeft: 8 + widest.depth * 14 }}
          aria-hidden="true"
        >
          <span className="tree-icon">▣</span>
          <span className="tree-label">{hostLabel(widest.host)}</span>
          <span className="badge-telnet">telnet</span>
        </div>
      )}
      <div className="sessions-header">
        <strong>Sessões</strong>
        <div className="sessions-header-actions">
          <button type="button" onClick={() => newFolder(null)} disabled={!tree}>
            Nova pasta
          </button>
          <button
            type="button"
            title="Cria a pasta TROUBLESHOOTING DESTINO com route servers públicos (RouteViews, AT&T)"
            onClick={() => void addRouters()}
            disabled={!tree}
          >
            Roteadores públicos
          </button>
          <button
            type="button"
            title="Importar sessões: arquivo do Rumvex (.npsess), planilha CSV ou sessões exportadas do MobaXterm (.mxtsessions)"
            onClick={() => importInput.current?.click()}
            disabled={!tree}
          >
            Importar
          </button>
          <button
            type="button"
            title="Exportar todas as sessões para um arquivo criptografado (.npsess)"
            onClick={startExport}
            disabled={!tree || tree.hosts.length === 0}
          >
            Exportar
          </button>
        </div>
        <input
          ref={importInput}
          type="file"
          accept=".npsess,.csv,.mxtsessions"
          hidden
          aria-label="Arquivo .npsess, CSV ou .mxtsessions para importar"
          onChange={(event) => {
            const file = event.target.files?.[0];
            // Limpa para o mesmo arquivo poder ser escolhido de novo (ex.: depois de corrigir).
            event.target.value = "";
            if (file) void startImport(file);
          }}
        />
      </div>

      <div className="sessions-search">
        <input
          type="search"
          value={search}
          placeholder="Buscar nome, IP ou pasta"
          aria-label="Buscar nas sessões"
          spellCheck={false}
          autoComplete="off"
          onChange={(event) => setSearch(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Escape") setSearch("");
          }}
        />
        {searching && view && (
          <span className="muted small">{plural(countHosts(view), "host", "hosts")}</span>
        )}
      </div>

      {loadError && <p className="error small pad">{loadError}</p>}

      {!searching && recents.length > 0 && (
        <div className="recents">
          <button
            type="button"
            className="section-title section-toggle muted small"
            aria-expanded={!hideRecents}
            onClick={() => {
              writePref("hideRecents", !hideRecents);
              setHideRecents(!hideRecents);
            }}
          >
            {hideRecents ? "▸" : "▾"} Recentes
          </button>
          {!hideRecents && (
            <div role="tree" aria-label="Acessos recentes">
              {recents.map((host) =>
                renderHost(
                  host,
                  0,
                  host.lastUsedAt === null ? undefined : timeAgo(host.lastUsedAt, now),
                ),
              )}
            </div>
          )}
        </div>
      )}

      <div className="tree" role="tree" aria-label="Sessões salvas">
        {view?.folders.map((node) =>
          renderFolder(
            node,
            0,
            view.folders.map((n) => ({
              parent: null,
              group: "folder" as const,
              kind: "folder" as const,
              id: n.folder.id,
            })),
          ),
        )}
        {view && view.hosts.length > 0 && renderLoose(view.hosts)}
        {view && view.folders.length === 0 && view.hosts.length === 0 && (
          <p className="muted small pad">
            {searching
              ? "Nada encontrado."
              : "Nenhuma sessão salva. Conecte pela barra de cima: o host aparece aqui."}
          </p>
        )}
      </div>

      {actions && <div className="sessions-actions">{actions}</div>}

      {menu && (
        <HostMenu
          x={menu.x}
          y={menu.y}
          onOpen={() => onOpenHost(menu.host)}
          onHistory={() => onHistory(menu.host)}
          onClose={closeMenu}
        />
      )}

      {notice && (
        <Modal title={notice.title} onCancel={() => setNotice(null)} scope="window">
          <div className="form">
            <div className="form-message">{notice.message}</div>
            <div className="actions">
              <button type="button" className="primary" autoFocus onClick={() => setNotice(null)}>
                Entendi
              </button>
            </div>
          </div>
        </Modal>
      )}

      {dialog && (
        <FormModal
          key={dialog.title}
          busy={busy}
          title={dialog.title}
          message={dialog.message}
          fields={dialog.fields}
          submitLabel={dialog.submitLabel}
          danger={dialog.danger}
          error={dialogError}
          onSubmit={submit}
          onCancel={() => {
            if (!busy) setDialog(null);
          }}
        />
      )}
    </aside>
  );
}

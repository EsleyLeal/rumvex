import type { HostInfo, SessionsTree } from "../../ipc/hosts";
import { parseTarget, type SshTarget } from "./target";

export type Protocol = HostInfo["protocol"];

/** Endereço digitado e por onde conectar. */
export type QuickTarget = SshTarget & { protocol: Protocol };

export interface ProtocolChoice {
  /** Clicou em "SSH" ou "Telnet": vale mais que o salvo. */
  explicit?: Protocol;
  /** Enter num endereço novo: o último protocolo escolhido. */
  fallback: Protocol;
}

export type QuickConnect =
  /** O texto é o nome de um host salvo: conecta no endereço dele. */
  | { kind: "host"; host: HostInfo }
  /** Mais de um host salvo com esse nome: o usuário escolhe. */
  | { kind: "choose"; hosts: HostInfo[] }
  /** Endereço digitado (IP ou nome DNS). */
  | { kind: "target"; target: QuickTarget }
  | { kind: "error"; message: string };

/** IPv4 ou IPv6 (nome de equipamento nunca tem esse formato). */
const isIpLiteral = (address: string) =>
  /^\d{1,3}(\.\d{1,3}){3}$/.test(address) || address.split(":").length > 2;

const normalize = (text: string) => text.trim().toLowerCase();

/**
 * Protocolo de um endereço digitado: o escolhido no clique; senão o do host salvo; senão o da
 * porta 22/23; senão o último usado. Endereço que tem SSH salvo, em qualquer porta, só abre por
 * Telnet com clique (ou porta 23 digitada e salva como Telnet). Sem a árvore não dá para saber o
 * que está salvo: SSH.
 */
function protocolFor(
  target: SshTarget,
  tree: SessionsTree | null,
  choice: ProtocolChoice,
): Protocol {
  if (choice.explicit) return choice.explicit;
  if (tree) {
    const address = normalize(target.address);
    const saved = tree.hosts.filter(
      (host) =>
        normalize(host.address) === address &&
        (target.port === undefined || host.port === target.port),
    );
    if (saved.some((host) => host.protocol === "ssh")) return "ssh";
    if (saved.length > 0) return "telnet";
  }
  if (target.port === 22) return "ssh";
  if (target.port === 23) return "telnet";
  return tree ? choice.fallback : "ssh";
}

/**
 * Interpreta a barra de conexão rápida. O nome do equipamento (description salva, ex.:
 * `RTR-LAB-01`) vale antes do DNS: ele vem do prompt e quase nunca está no DNS.
 * IP digitado é sempre o próprio IP: um host salvo com nome igual a outro IP (ex.: CSV
 * adulterado) não pode desviar a conexão.
 */
export function resolveQuickConnect(
  input: string,
  tree: SessionsTree | null,
  choice: ProtocolChoice = { fallback: "ssh" },
): QuickConnect {
  const parsed = parseTarget(input);
  const toTarget = (address: string, port?: number): QuickConnect => {
    const protocol = protocolFor({ address, port }, tree, choice);
    return { kind: "target", target: { address, port, protocol } };
  };
  if (parsed.ok && isIpLiteral(parsed.address)) {
    return toTarget(parsed.address, parsed.port);
  }
  const name = normalize(input);
  if (name !== "" && tree) {
    const named = tree.hosts.filter(
      (host) => host.description !== null && normalize(host.description) === name,
    );
    // Mesmo nome em SSH e Telnet: o botão clicado desempata.
    const clicked = named.filter((host) => host.protocol === choice.explicit);
    const hosts = clicked.length > 0 ? clicked : named;
    const [first] = hosts;
    if (first && hosts.length === 1) {
      const { explicit } = choice;
      // Pediu o outro protocolo: mesmo endereço, porta padrão dele.
      return explicit && explicit !== first.protocol
        ? toTarget(first.address)
        : { kind: "host", host: first };
    }
    if (hosts.length > 1) return { kind: "choose", hosts };
  }
  if (!parsed.ok) return { kind: "error", message: parsed.message };
  return toTarget(parsed.address, parsed.port);
}

/**
 * Hosts salvos com nome, para a lista da seta: filtrados pelo texto digitado (nome ou IP,
 * sem diferenciar maiúsculas) e em ordem alfabética do nome.
 */
export function quickSuggestions(tree: SessionsTree | null, filter = ""): HostInfo[] {
  if (!tree) return [];
  const text = normalize(filter);
  return tree.hosts
    .filter(
      (host) =>
        host.description !== null &&
        (text === "" || normalize(host.description).includes(text) || host.address.includes(text)),
    )
    .sort(
      (a, b) =>
        (a.description ?? "").localeCompare(b.description ?? "", "pt-BR", { numeric: true }) ||
        a.address.localeCompare(b.address),
    );
}

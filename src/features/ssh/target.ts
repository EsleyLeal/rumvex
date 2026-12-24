/** Endereço digitado na conexão rápida, já separado em host e porta. */
export interface SshTarget {
  address: string;
  /** Ausente = padrão do protocolo. */
  port?: number;
}

export type ParsedTarget = ({ ok: true } & SshTarget) | { ok: false; message: string };

/** Igual ao teto de endereço do backend (nome DNS tem até 253). */
const MAX_ADDRESS = 255;

function parsePort(text: string): number | null {
  if (!/^\d{1,5}$/.test(text)) return null;
  const port = Number(text);
  return port >= 1 && port <= 65535 ? port : null;
}

const fail = (message: string): ParsedTarget => ({ ok: false, message });

/**
 * Interpreta `host`, `host:porta`, IPv6 puro (`2001:db8::1`) ou IPv6 com porta
 * (`[2001:db8::1]:2222`). O backend valida de novo; aqui é só para dar erro rápido na tela.
 */
export function parseTarget(input: string): ParsedTarget {
  const text = input.trim();
  if (text === "") return fail("informe o IP ou o nome do equipamento");
  // eslint-disable-next-line no-control-regex -- recusar espaço e controles é o objetivo
  if (/[\s\u0000-\u001f\u007f-\u009f]/.test(text)) return fail("o endereço não pode ter espaços");
  if (text.includes("@")) return fail("informe só o endereço; o usuário é pedido depois");

  let address: string;
  let portText: string | undefined;
  if (text.startsWith("[")) {
    const match = /^\[([^[\]]+)\](?::(.*))?$/.exec(text);
    if (!match) return fail("IPv6 com porta: use [endereço]:porta");
    address = match[1] as string;
    portText = match[2];
  } else {
    const colons = text.split(":").length - 1;
    if (colons === 1) {
      [address, portText] = text.split(":") as [string, string];
    } else {
      // Nenhum ":" = host; dois ou mais = IPv6 sem porta.
      address = text;
    }
  }

  if (address === "") return fail("informe o IP ou o nome do equipamento");
  if (address.length > MAX_ADDRESS) return fail("endereço longo demais");
  // Mesma lista do backend (`normalize_address`): só ASCII, sem caractere invisível ou de
  // inversão de texto que disfarce o endereço no título da aba.
  if (!/^[A-Za-z0-9.:_%-]+$/.test(address) || address.startsWith("-")) {
    return fail("use só IP ou nome do equipamento (letras, números, . - : _)");
  }
  if (portText === undefined) return { ok: true, address };
  const port = parsePort(portText);
  if (port === null) return fail("porta inválida (use 1 a 65535)");
  return { ok: true, address, port };
}

/** `host`, `host:porta` ou `[v6]:porta`; a porta padrão do protocolo (22 no SSH) é omitida. */
export function formatTarget(
  address: string,
  port: number | undefined | null,
  defaultPort = 22,
): string {
  if (port === undefined || port === null || port === defaultPort) return address;
  return address.includes(":") ? `[${address}]:${port}` : `${address}:${port}`;
}

/** Título da aba: `192.0.2.33 · RTR-LAB-01`. */
export function sshTitle(
  address: string,
  port: number | undefined | null,
  description: string | null,
  defaultPort = 22,
): string {
  const target = formatTarget(address, port, defaultPort);
  return description ? `${target} · ${description}` : target;
}

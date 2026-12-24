/**
 * Significado de IPs e números de AS especiais, pelas normas públicas (RFCs da IETF e registros
 * da IANA). Não identifica dono de nada: só diz "é privado", "é de documentação" etc.
 */
export interface NumberInfo {
  /** Ex.: "IP privado". */
  label: string;
  /** Explicação curta para o analista. */
  detail: string;
  /** Norma de onde vem (ex.: "RFC 1918"). */
  source: string;
}

interface Ipv4Range {
  base: number;
  bits: number;
  info: NumberInfo;
}

function toInt(ip: string): number | null {
  const parts = ip.split(".");
  if (parts.length !== 4) return null;
  let value = 0;
  for (const part of parts) {
    if (!/^\d{1,3}$/.test(part)) return null;
    const n = Number(part);
    if (n > 255) return null;
    value = value * 256 + n;
  }
  return value;
}

function range(cidr: string, info: NumberInfo): Ipv4Range {
  const [ip = "", bits = "0"] = cidr.split("/");
  return { base: toInt(ip) ?? 0, bits: Number(bits), info };
}

const PRIVATE: NumberInfo = {
  label: "IP privado",
  detail: "Não é roteado na internet; usado dentro de redes (gerência, LAN, VPN).",
  source: "RFC 1918",
};
const DOC: NumberInfo = {
  label: "IP de documentação",
  detail: "Reservado para exemplos em manuais e documentação; não deve aparecer em rede real.",
  source: "RFC 5737",
};

/** Do mais específico para o mais amplo. */
const IPV4_RANGES: Ipv4Range[] = [
  range("255.255.255.255/32", {
    label: "Broadcast limitado",
    detail: "Endereço de broadcast da rede local; não é roteado.",
    source: "RFC 919",
  }),
  range("192.0.0.0/24", {
    label: "IP reservado (IETF)",
    detail: "Bloco reservado para protocolos da IETF.",
    source: "RFC 6890",
  }),
  range("192.0.2.0/24", DOC),
  range("198.51.100.0/24", DOC),
  range("203.0.113.0/24", DOC),
  range("198.18.0.0/15", {
    label: "IP de teste de desempenho",
    detail: "Reservado para testes de benchmark entre equipamentos.",
    source: "RFC 2544",
  }),
  range("169.254.0.0/16", {
    label: "IP link-local",
    detail: "Autoconfigurado quando não há DHCP; só vale no próprio segmento.",
    source: "RFC 3927",
  }),
  range("192.168.0.0/16", PRIVATE),
  range("172.16.0.0/12", PRIVATE),
  range("100.64.0.0/10", {
    label: "IP de CGNAT (compartilhado)",
    detail: "Espaço do provedor para CGNAT entre o cliente e o NAT; não é roteado na internet.",
    source: "RFC 6598",
  }),
  range("10.0.0.0/8", PRIVATE),
  range("127.0.0.0/8", {
    label: "Loopback",
    detail: "O próprio equipamento; nunca sai para a rede.",
    source: "RFC 1122",
  }),
  range("0.0.0.0/8", {
    label: '"Esta rede"',
    detail: "Usado como origem antes de ter IP (0.0.0.0) ou como rota padrão (0.0.0.0/0).",
    source: "RFC 1122",
  }),
  range("224.0.0.0/4", {
    label: "IP multicast",
    detail: "Destino de grupo (OSPF, IPTV, VRRP…), não de um equipamento só.",
    source: "RFC 5771",
  }),
  range("240.0.0.0/4", {
    label: "IP reservado (classe E)",
    detail: "Reservado para uso futuro; não é usado em redes normais.",
    source: "RFC 1112",
  }),
];

/** O que o IPv4 significa, ou `null` se for um IP público comum. */
export function ipv4Info(ip: string): NumberInfo | null {
  const value = toInt(ip);
  if (value === null) return null;
  for (const { base, bits, info } of IPV4_RANGES) {
    const size = 2 ** (32 - bits);
    if (value >= base && value < base + size) return info;
  }
  return null;
}

const AS_PRIVATE: NumberInfo = {
  label: "AS privado",
  detail: "Uso interno (ex.: BGP com cliente ou dentro de uma VPN); não deve ir para a internet.",
  source: "RFC 6996",
};
const AS_DOC: NumberInfo = {
  label: "AS de documentação",
  detail: "Reservado para exemplos em manuais; não deve aparecer em rede real.",
  source: "RFC 5398",
};
const AS_RESERVED_LAST: NumberInfo = {
  label: "AS reservado",
  detail: "O último número da faixa; não pode ser usado.",
  source: "RFC 7300",
};

const AS_RANGES: Array<{ from: number; to: number; info: NumberInfo }> = [
  {
    from: 0,
    to: 0,
    info: {
      label: "AS reservado (AS 0)",
      detail: "Não pode ser usado em sessão BGP; marca prefixo que não deve ser originado (RPKI).",
      source: "RFC 7607",
    },
  },
  {
    from: 23456,
    to: 23456,
    info: {
      label: "AS_TRANS",
      detail:
        "Aparece quando um equipamento sem suporte a AS de 4 bytes fala com um AS de 4 bytes.",
      source: "RFC 6793",
    },
  },
  { from: 64496, to: 64511, info: AS_DOC },
  { from: 64512, to: 65534, info: AS_PRIVATE },
  { from: 65535, to: 65535, info: AS_RESERVED_LAST },
  { from: 65536, to: 65551, info: AS_DOC },
  {
    from: 65552,
    to: 131071,
    info: {
      label: "AS reservado (IANA)",
      detail: "Faixa reservada pela IANA; não deveria aparecer em uso.",
      source: "IANA",
    },
  },
  { from: 4200000000, to: 4294967294, info: AS_PRIVATE },
  { from: 4294967295, to: 4294967295, info: AS_RESERVED_LAST },
];

/** O que o número de AS significa, ou `null` se for um AS público comum (ou inválido). */
export function asnInfo(asn: number): NumberInfo | null {
  if (!Number.isInteger(asn) || asn < 0 || asn > 4294967295) return null;
  return AS_RANGES.find(({ from, to }) => asn >= from && asn <= to)?.info ?? null;
}

/** Um número de AS achado numa linha: posição e texto **só do número**. */
export interface AsnMatch {
  index: number;
  text: string;
  asn: number;
}

/**
 * AS escrito de forma explícita: `AS65001`, `AS 65001`, `remote-as 65001`, `peer-as 65001`,
 * `local AS number 65001`, `AS number : 65001`. Número solto numa coluna não é reconhecido
 * (seria chute).
 */
const ASN_PATTERN =
  /(?:(?<![A-Za-z0-9])AS[ ]?|(?:remote-as|peer-as|local-as|remote AS|local AS|neighbor AS|AS number|as-number|autonomous-system)[ ]*:?[ ]*)(\d{1,10})(?![\d.])/gi;

const MAX_PER_LINE = 64;

export function findAsns(line: string): AsnMatch[] {
  const found: AsnMatch[] = [];
  for (const match of line.matchAll(ASN_PATTERN)) {
    const digits = match[1] ?? "";
    const asn = Number(digits);
    if (!digits || asn > 4294967295) continue;
    // "as 100" minúsculo solto é texto comum (ex.: "set as"); só vale AS maiúsculo ou palavra-chave.
    if (/^as ?\d/.test(match[0])) continue;
    found.push({ index: match.index + match[0].length - digits.length, text: digits, asn });
    if (found.length >= MAX_PER_LINE) break;
  }
  return found;
}

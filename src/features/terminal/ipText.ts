/** Um IPv4 encontrado numa linha do terminal. */
export interface IpMatch {
  /** Posição do primeiro caractere na linha (0 = início). */
  index: number;
  text: string;
}

const OCTET = "(?:25[0-5]|2[0-4]\\d|1\\d\\d|[1-9]?\\d)";

/**
 * IPv4 isolado: aceita `IP:porta`, `IP/30`, `IP,` e ponto final de frase. Antes não pode haver
 * letra, dígito, `.` ou `:` colado; depois, nem dígito nem `.dígito` (não pega pedaço de OID
 * `1.3.6.1.2.1`, versão `15.2.4.5.1` nem de IPv6).
 */
const IPV4_PATTERN = new RegExp(
  `(?<![0-9A-Za-z.:])${OCTET}(?:\\.${OCTET}){3}(?![0-9]|\\.[0-9])`,
  "g",
);

/** Máximo de IPs por linha (linha gigante não trava o hover). */
const MAX_PER_LINE = 64;

export function findIpv4(line: string): IpMatch[] {
  const found: IpMatch[] = [];
  for (const match of line.matchAll(IPV4_PATTERN)) {
    found.push({ index: match.index, text: match[0] });
    if (found.length >= MAX_PER_LINE) break;
  }
  return found;
}

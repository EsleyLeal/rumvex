// Gera crates/rumvex-core/data/oui.tsv a partir do oui.csv do IEEE (MA-L).
//
// Uso (PowerShell, na raiz do repositório):
//   node scripts/gerar-oui.mjs "$env:USERPROFILE\Downloads\oui.csv"
//
// O CSV vem de https://standards-oui.ieee.org/oui/oui.csv (baixar no navegador: o site recusa
// download automático). O arquivo gerado tem uma linha por prefixo: `AABBCC<TAB>Fabricante`,
// em ordem, com os nomes limpos (sem caracteres de controle, invisíveis ou de inversão de texto).
// O endereço das empresas é descartado (não é usado e só aumentaria o binário).

import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";

const MAX_NAME = 100;
const OUTPUT = "crates/rumvex-core/data/oui.tsv";

/** Lê CSV com campos entre aspas (vírgulas e aspas duplicadas dentro do campo). */
function parseCsv(text) {
  const rows = [];
  let row = [];
  let field = "";
  let quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') {
        field += '"';
        i++;
      } else if (c === '"') {
        quoted = false;
      } else {
        field += c;
      }
    } else if (c === '"') {
      quoted = true;
    } else if (c === ",") {
      row.push(field);
      field = "";
    } else if (c === "\n" || c === "\r") {
      if (c === "\r" && text[i + 1] === "\n") i++;
      row.push(field);
      rows.push(row);
      row = [];
      field = "";
    } else {
      field += c;
    }
  }
  if (field !== "" || row.length > 0) {
    row.push(field);
    rows.push(row);
  }
  return rows;
}

/**
 * Controles C0/C1, invisíveis (zero-width, preenchimentos Hangul, seletores de variação,
 * tags) e marcas de direção de texto (bidi). Mesma lista do teste do `mac.rs`.
 */
const INVISIBLE =
  /[\u0000-\u001f\u007f-\u009f\u00ad\u034f\u061c\u115f\u1160\u180e\u200b-\u200f\u2028-\u202e\u2060-\u206f\u3164\ufe00-\ufe0f\ufeff\uffa0\ufff9-\ufffb\u{e0000}-\u{e007f}]/gu;

/** Tira controles (C0/C1), invisíveis e marcas de direção de texto; junta espaços. */
function cleanName(name) {
  const clean = name.replace(INVISIBLE, " ").replace(/\s+/g, " ").trim();
  return clean.length > MAX_NAME ? clean.slice(0, MAX_NAME).trimEnd() : clean;
}

const input = process.argv[2];
if (!input) {
  console.error("informe o caminho do oui.csv");
  process.exit(1);
}

const raw = readFileSync(input);
const sha256 = createHash("sha256").update(raw).digest("hex");
const rows = parseCsv(raw.toString("utf8").replace(/^\ufeff/, ""));
const header = rows.shift();
if (
  header?.[0] !== "Registry" ||
  header?.[1] !== "Assignment" ||
  header?.[2] !== "Organization Name"
) {
  console.error("cabeçalho inesperado: não parece o oui.csv do IEEE");
  process.exit(1);
}

const byPrefix = new Map();
let skipped = 0;
for (const row of rows) {
  if (row.length === 1 && row[0] === "") continue;
  const [registry, assignment, organization] = row;
  const prefix = (assignment ?? "").toUpperCase();
  const name = cleanName(organization ?? "");
  if (registry !== "MA-L" || !/^[0-9A-F]{6}$/.test(prefix) || name === "") {
    skipped++;
    continue;
  }
  byPrefix.set(prefix, name);
}

const lines = [...byPrefix.entries()]
  .sort(([a], [b]) => (a < b ? -1 : 1))
  .map(([prefix, name]) => `${prefix}\t${name}`);
const now = new Date();
const today = [now.getFullYear(), now.getMonth() + 1, now.getDate()]
  .map((n) => String(n).padStart(2, "0"))
  .join("-");
const content =
  `# Fabricantes por prefixo de MAC (OUI, MA-L). Fonte: IEEE Registration Authority,\n` +
  `# https://standards-oui.ieee.org/oui/oui.csv (lista pública). Gerado em ${today} por\n` +
  `# scripts/gerar-oui.mjs. Não editar à mão.\n` +
  `# SHA-256 do oui.csv de origem: ${sha256}\n` +
  lines.join("\n") +
  "\n";
writeFileSync(OUTPUT, content, "utf8");
console.log(`${lines.length} prefixos gravados em ${OUTPUT} (${skipped} linhas ignoradas)`);

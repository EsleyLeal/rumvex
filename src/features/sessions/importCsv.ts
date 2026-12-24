import type { ImportInfo } from "../../ipc/hosts";

/** Igual ao teto do backend (`MAX_IMPORT_BYTES`): evita ler um arquivo enorme à toa. */
export const MAX_IMPORT_BYTES = 1024 * 1024;

/**
 * Texto do CSV. UTF-8 por padrão; se não for UTF-8 válido, Windows-1252, que é como o Excel
 * salva em "CSV (separado por vírgulas)". Sem isso, "CAFÉ" viraria "CAF�".
 */
export function decodeCsv(bytes: ArrayBuffer): string {
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return new TextDecoder("windows-1252").decode(bytes);
  }
}

const count = (n: number, um: string, varios: string) => `${n} ${n === 1 ? um : varios}`;

/** Frases da prévia: o que entra, o que fica como está e o que é texto puro. */
export function importSummary(info: ImportInfo): string[] {
  const lines: string[] = [];
  if (info.created > 0) {
    const folders =
      info.foldersCreated > 0
        ? ` e ${count(info.foldersCreated, "pasta nova", "pastas novas")}`
        : "";
    lines.push(`${count(info.created, "host novo", "hosts novos")}${folders}.`);
  } else {
    lines.push("Nenhum host novo neste arquivo.");
  }
  if (info.existing > 0) {
    lines.push(
      `${count(info.existing, "host já cadastrado fica como está", "hosts já cadastrados ficam como estão")}` +
        ": nome, pasta e login não mudam.",
    );
  }
  if (info.shortcuts > 0) {
    lines.push(`${count(info.shortcuts, "atalho novo", "atalhos novos")} em outras pastas.`);
  }
  if (info.telnet > 0) {
    lines.push(
      `${count(info.telnet, "dos novos é", "dos novos são")} Telnet ` +
        "(texto puro, sem criptografia).",
    );
  }
  return lines;
}

import type { ImportInfo } from "../../ipc/hosts";
import { hiddenChars } from "../terminal/paste";
import { importSummary } from "./importCsv";

/** Linhas com erro mostradas na tela; o resto vira "e mais N". */
const MAX_ISSUES = 20;

/**
 * Resumo da importação: o que entra e quais linhas do arquivo serão puladas. `extra` acrescenta
 * frases (ex.: o que ficou de fora do MobaXterm); `lineLabel` troca "linha N" pelo nome da sessão
 * quando o CSV foi gerado pelo Rumvex e o número da linha não diz nada a quem importa.
 */
export function ImportPreview({
  info,
  extra,
  lineLabel,
}: {
  info: ImportInfo;
  extra?: string[];
  lineLabel?: (line: number) => string | undefined;
}) {
  const hidden = info.issues.length - MAX_ISSUES;
  return (
    <div className="import-preview">
      {importSummary(info).map((line) => (
        <p key={line}>{line}</p>
      ))}
      {extra?.map((line) => (
        <p key={line}>{line}</p>
      ))}
      {info.issues.length > 0 && (
        <div className="warning">
          <p>Linhas com erro, que não entram:</p>
          <ul>
            {info.issues.slice(0, MAX_ISSUES).map((issue) => (
              <li key={issue.line}>
                {describeLine(issue.line, lineLabel)}: {issue.reason}
              </li>
            ))}
            {hidden > 0 && <li>e mais {hidden}</li>}
          </ul>
        </div>
      )}
    </div>
  );
}

/**
 * "sessão “nome”" quando há nome; "linha N" sem nome ou se o nome tiver caracteres invisíveis,
 * de controle ou de direção (bidi), que poderiam embaralhar a frase da prévia.
 */
export function describeLine(
  line: number,
  lineLabel?: (line: number) => string | undefined,
): string {
  const name = lineLabel?.(line);
  return name && hiddenChars(name) === 0 ? `sessão “${name}”` : `linha ${line}`;
}

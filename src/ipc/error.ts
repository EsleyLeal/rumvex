/** Espelha `ErrorKind` de `src-tauri/src/commands/error.rs` (serde camelCase). */
export type CommandErrorKind =
  // Sessão
  | "notFound"
  | "closed"
  | "busy"
  | "tooLarge"
  | "limit"
  | "invalidSize"
  | "openFailed"
  | "unsupported"
  | "internal"
  // Entrada e dados salvos
  | "invalidInput"
  | "conflict"
  | "storeUnavailable"
  | "secretUnavailable"
  // SSH
  | "loginRequired"
  | "unreachable"
  | "refused"
  | "timeout"
  | "hostKeyChanged"
  | "hostKeyNotTrusted"
  | "noCommonAlgorithm"
  | "authFailed"
  /** A senha salva foi recusada: abrir o login (nunca repetir a salva). */
  | "savedPasswordRejected"
  | "invalidKey"
  /** O equipamento não aceitou a chave privada para este usuário. */
  | "keyRejected"
  | "channelRefused"
  | "protocol";

/** Espelha `CommandError`: é o valor com que a Promise de qualquer comando é rejeitada. */
export interface CommandError {
  kind: CommandErrorKind;
  /** Mensagem curta em pt-BR, pronta para mostrar. Nunca traz segredo. */
  message: string;
}

/** `true` se `error` é um `CommandError` do backend com essa categoria. */
export function isCommandError(error: unknown, kind?: CommandErrorKind): error is CommandError {
  const e = error as Partial<CommandError> | null;
  return (
    typeof e?.kind === "string" &&
    typeof e.message === "string" &&
    (kind === undefined || e.kind === kind)
  );
}

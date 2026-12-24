import { useCallback, useEffect, useRef, useState } from "react";

import { checkUpdate, installUpdate, type UpdateInfo, type UpdateProgress } from "../../ipc/update";

/** Primeira verificação um pouco depois de abrir (não atrasa o início). */
const FIRST_CHECK_MS = 10_000;
/** Depois, de tempos em tempos com o app aberto. */
const CHECK_EVERY_MS = 6 * 60 * 60 * 1000;

export type UpdateState =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "upToDate" }
  | { kind: "offline" }
  | { kind: "available"; info: UpdateInfo }
  | { kind: "installing"; info: UpdateInfo; progress: UpdateProgress | null }
  | { kind: "failed"; info: UpdateInfo; message: string };

/** Texto do progresso da instalação. */
export function progressLabel(progress: UpdateProgress | null): string {
  if (!progress) return "Preparando…";
  if (progress.kind === "installing") return "Instalando… o Rumvex vai fechar e abrir de novo.";
  return progress.percent === null ? "Baixando…" : `Baixando… ${progress.percent}%`;
}

/**
 * Atualizações: verifica sozinho (em silêncio se não houver internet) e guarda o estado para a
 * faixa e para Configurações. "Depois" esconde a faixa até o app abrir de novo.
 */
export function useUpdates(enabled = true) {
  const [state, setState] = useState<UpdateState>({ kind: "idle" });
  const [dismissed, setDismissed] = useState<string | null>(null);
  const busy = useRef(false);

  const check = useCallback(async () => {
    if (busy.current) return;
    busy.current = true;
    setState((s) => (s.kind === "installing" ? s : { kind: "checking" }));
    try {
      const info = await checkUpdate();
      setState((s) =>
        s.kind === "installing" ? s : info ? { kind: "available", info } : { kind: "upToDate" },
      );
    } catch {
      setState((s) => (s.kind === "installing" ? s : { kind: "offline" }));
    } finally {
      busy.current = false;
    }
  }, []);

  useEffect(() => {
    if (!enabled) return;
    const first = setTimeout(() => void check(), FIRST_CHECK_MS);
    const every = setInterval(() => void check(), CHECK_EVERY_MS);
    return () => {
      clearTimeout(first);
      clearInterval(every);
    };
  }, [check, enabled]);

  const install = useCallback((info: UpdateInfo) => {
    setState({ kind: "installing", info, progress: null });
    installUpdate(info.version, (progress) => {
      setState((s) => (s.kind === "installing" ? { ...s, progress } : s));
    }).catch((error: unknown) => {
      const message =
        error && typeof error === "object" && "message" in error
          ? String((error as { message: unknown }).message)
          : "não foi possível instalar a atualização";
      setState({ kind: "failed", info, message });
    });
  }, []);

  const dismiss = useCallback((version: string) => setDismissed(version), []);

  return { state, check, install, dismiss, dismissed };
}

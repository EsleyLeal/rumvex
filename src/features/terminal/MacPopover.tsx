import { useEffect, useState } from "react";

import { isCommandError } from "../../ipc/error";
import { lookupMac, type MacInfo } from "../../ipc/mac";
import { macFormats } from "./macText";

/** Consultas já feitas (a lista é fixa; o mesmo MAC aparece muitas vezes numa tabela). */
const cache = new Map<string, Promise<MacInfo>>();
const MAX_CACHE = 2000;

function cachedLookup(mac: string): Promise<MacInfo> {
  const key = mac.toLowerCase();
  let pending = cache.get(key);
  if (!pending) {
    if (cache.size >= MAX_CACHE) cache.clear();
    pending = lookupMac(mac);
    // Erro não fica guardado: a próxima passada do mouse tenta de novo.
    pending.catch(() => cache.delete(key));
    cache.set(key, pending);
  }
  return pending;
}

interface MacPopoverProps {
  mac: string;
  /** Posição do mouse na janela. */
  x: number;
  y: number;
  onMouseEnter: () => void;
  onMouseLeave: () => void;
}

const WIDTH = 320;

/** Balão do MAC: fabricante e, quando há, o que o endereço significa (VRRP, HSRP…). */
export function MacPopover({ mac, x, y, onMouseEnter, onMouseLeave }: MacPopoverProps) {
  const [info, setInfo] = useState<MacInfo | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    cachedLookup(mac)
      .then((result) => {
        if (current) setInfo(result);
      })
      .catch((e: unknown) => {
        if (current) setError(isCommandError(e) ? e.message : "erro ao consultar");
      });
    return () => {
      current = false;
    };
  }, [mac]);

  const formats = macFormats(mac);
  // Abre abaixo e à direita do mouse, sem sair da janela.
  const left = Math.max(8, Math.min(x + 12, window.innerWidth - WIDTH - 8));
  const top = y + 150 > window.innerHeight ? Math.max(8, y - 150) : y + 16;

  return (
    <div
      className="mac-popover"
      role="tooltip"
      style={{ left, top, width: WIDTH }}
      onMouseEnter={onMouseEnter}
      onMouseLeave={onMouseLeave}
    >
      <div className="mono small muted">{formats?.standard ?? mac}</div>
      {error && <div className="error small">{error}</div>}
      {!info && !error && <div className="muted small">consultando…</div>}
      {info && (
        <>
          {(info.vendor || info.kind === "universal") && (
            <div className="mac-vendor">
              {info.vendor ?? "Fabricante não encontrado na lista do IEEE"}
            </div>
          )}
          {info.note && <div className="small mac-note">{info.note}</div>}
        </>
      )}
    </div>
  );
}

import { hostLabel } from "../sessions/tree";
import type { NumberInfo } from "./numberInfo";
import type { SavedMatch } from "./sessionLinks";

interface HostPopoverProps {
  ip: string;
  matches: SavedMatch[];
  /** Faixa especial do IP (privado, CGNAT…), se houver. */
  info: NumberInfo | null;
  /** Posição do mouse na janela. */
  x: number;
  y: number;
}

const WIDTH = 320;

/** Balão do IP: sessão salva (nome, protocolo, pasta) e/ou o que a faixa significa. Texto puro. */
export function HostPopover({ ip, matches, info, x, y }: HostPopoverProps) {
  const left = Math.max(8, Math.min(x + 12, window.innerWidth - WIDTH - 8));
  const top = y + 120 > window.innerHeight ? Math.max(8, y - 120) : y + 16;
  return (
    <div className="mac-popover host-popover" role="tooltip" style={{ left, top, width: WIDTH }}>
      <div className="mono small muted">{ip}</div>
      {matches.map(({ host, folder }) => (
        <div key={host.id}>
          <span className="mac-vendor">{hostLabel(host)}</span>{" "}
          <span className="small muted">
            · {host.protocol === "telnet" ? "Telnet" : "SSH"}
            {folder ? ` · ${folder}` : ""}
          </span>
        </div>
      ))}
      {info && <InfoLines info={info} />}
      {matches.length > 0 && <div className="small muted">Duplo clique para abrir</div>}
    </div>
  );
}

/** Faixa especial: rótulo, explicação e a norma de onde vem. */
export function InfoLines({ info }: { info: NumberInfo }) {
  return (
    <>
      <div className="mac-vendor">{info.label}</div>
      <div className="small mac-note">{info.detail}</div>
      <div className="small muted">Fonte: {info.source}</div>
    </>
  );
}

/** Balão do AS especial (privado, documentação, reservado). */
export function AsPopover({
  asn,
  info,
  x,
  y,
}: {
  asn: number;
  info: NumberInfo;
  x: number;
  y: number;
}) {
  const left = Math.max(8, Math.min(x + 12, window.innerWidth - WIDTH - 8));
  const top = y + 120 > window.innerHeight ? Math.max(8, y - 120) : y + 16;
  return (
    <div className="mac-popover host-popover" role="tooltip" style={{ left, top, width: WIDTH }}>
      <div className="mono small muted">AS {asn}</div>
      <InfoLines info={info} />
    </div>
  );
}

import { useCallback, useRef, useState } from "react";

import type { ShellKind } from "../ipc/session";
import { IS_LINUX } from "../shared/platform";
import { useDismiss } from "./useDismiss";

/** "+" da barra: abre um shell local, ou o console serial, numa aba nova. */
export function NewTabMenu({
  onOpen,
  onSerial,
}: {
  onOpen: (shell: ShellKind) => void;
  onSerial: () => void;
}) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, rootRef, close);

  const choose = (shell: ShellKind) => {
    setOpen(false);
    onOpen(shell);
  };

  const chooseSerial = () => {
    setOpen(false);
    onSerial();
  };

  return (
    <div className="menu-anchor" ref={rootRef}>
      <button
        type="button"
        className="icon-button"
        aria-label="Nova aba"
        aria-expanded={open}
        title={IS_LINUX ? "Nova aba (terminal do Linux, serial)" : "Nova aba (local, serial)"}
        onClick={() => setOpen(!open)}
      >
        +
      </button>
      {open && (
        <div className="menu" role="menu">
          {IS_LINUX ? (
            <button type="button" role="menuitem" onClick={() => choose("system")}>
              Terminal do Linux
            </button>
          ) : (
            <>
              <button type="button" role="menuitem" onClick={() => choose("powershell")}>
                PowerShell
              </button>
              <button type="button" role="menuitem" onClick={() => choose("cmd")}>
                Prompt de comando (cmd)
              </button>
              <button
                type="button"
                role="menuitem"
                title="Precisa do WSL instalado no Windows"
                onClick={() => choose("wsl")}
              >
                Linux (WSL)
              </button>
            </>
          )}
          <button
            type="button"
            role="menuitem"
            title="Console por cabo serial (porta COM)"
            onClick={chooseSerial}
          >
            Serial (console)…
          </button>
        </div>
      )}
    </div>
  );
}

import { useEffect, useRef, useState } from "react";

import "./Splash.css";
import { playSplashSound, splashSoundEnabled } from "./splashSound";

/**
 * Quanto a animação fica na tela antes de sumir (ms). O nome termina de aparecer em ~3,3 s;
 * depois a marca fica parada ~2,2 s para o analista ver cores e formato.
 */
const SHOW_MS = 5500;
/** Duração do sumiço (igual ao CSS). */
const FADE_MS = 600;

/**
 * Abertura com a marca (bússola do piloto). Fica por cima do app: o terminal já sobe por baixo,
 * então nada espera a animação. Qualquer tecla ou clique pula (a tecla não chega ao terminal).
 */
export function Splash({ onDone }: { onDone: () => void }) {
  const [leaving, setLeaving] = useState(false);

  // Som junto com a agulha; pular a abertura (tecla, clique) cala o som na hora.
  const stopSound = useRef<(() => void) | null>(null);
  useEffect(() => {
    if (!splashSoundEnabled()) return;
    const stop = playSplashSound();
    stopSound.current = stop;
    return stop;
  }, []);

  useEffect(() => {
    const timer = window.setTimeout(() => setLeaving(true), SHOW_MS);
    const skip = (event: Event) => {
      event.preventDefault();
      event.stopPropagation();
      setLeaving(true);
    };
    window.addEventListener("keydown", skip, true);
    window.addEventListener("pointerdown", skip, true);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("keydown", skip, true);
      window.removeEventListener("pointerdown", skip, true);
    };
  }, []);

  useEffect(() => {
    if (!leaving) return;
    stopSound.current?.();
    const timer = window.setTimeout(onDone, FADE_MS);
    return () => window.clearTimeout(timer);
  }, [leaving, onDone]);

  return (
    <div className={leaving ? "splash leaving" : "splash"} aria-hidden="true">
      <div className="splash-content">
        <svg className="splash-logo" viewBox="0 0 128 128" width="160" height="160">
          <circle className="splash-ring" cx="64" cy="64" r="44" />
          {/* Pacotes percorrendo a rede */}
          <g className="splash-packets">
            <circle cx="64" cy="20" r="3.5" />
            <circle cx="64" cy="108" r="3.5" />
          </g>
          {[
            [64, 20],
            [108, 64],
            [64, 108],
            [20, 64],
          ].map(([cx, cy], i) => (
            <g key={i} style={{ animationDelay: `${800 + i * 220}ms` }} className="splash-node">
              <circle className="splash-ping" cx={cx} cy={cy} r="9" />
              <circle className="splash-dot" cx={cx} cy={cy} r="9" />
            </g>
          ))}
          <g className="splash-needle">
            <path d="M89 39 L73 73 L55 55 Z" fill="#FBBF24" />
            <path d="M39 89 L55 55 L73 73 Z" fill="#FBBF24" fillOpacity="0.45" />
            <circle cx="64" cy="64" r="5.5" fill="#0d1117" stroke="#FBBF24" strokeWidth="3" />
          </g>
        </svg>
        <div className="splash-name">
          <b>Net</b>Pilot
        </div>
        <div className="splash-tagline">terminal para redes</div>
      </div>
    </div>
  );
}

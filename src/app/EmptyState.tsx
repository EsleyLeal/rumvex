import { useEffect, useRef, useState, type CSSProperties } from "react";

import { needleAngle, stepNeedle, type NeedleState } from "./compass";
import "./EmptyState.css";

/** Cores divertidas que a agulha ganha ao voltar do "voo". A primeira é o âmbar da marca. */
const PALETTE = [
  "#FBBF24", // âmbar (padrão)
  "#38BDF8", // azul-céu
  "#A78BFA", // violeta
  "#34D399", // esmeralda
  "#F472B6", // rosa
  "#FB7185", // coral
  "#FACC15", // amarelo
  "#F97316", // laranja
];

/** Cada clique acelera o giro em tantos graus por quadro. */
const SPIN_KICK = 7;
/** Acima desta velocidade de giro (graus/quadro) a agulha sai voando. */
const FLING_SPEED = 46;
/** Atrito do giro por quadro: se parar de clicar, ele desacelera e volta a seguir o mouse. */
const SPIN_FRICTION = 0.99;
/** Abaixo disso, o giro é dado como acabado e a agulha volta a seguir o mouse. */
const SPIN_MIN = 1.5;
/** Distância (unidades do desenho) em que a agulha é dada como fora da tela. */
const OFF_SCREEN = 170;

type Mode = "follow" | "spin" | "fling" | "gone";

/**
 * Tela sem abas: a marca (bússola do piloto) com a agulha seguindo o mouse.
 *
 * Easter egg: clicar no centro da agulha acelera o giro a cada clique; ao passar de certa
 * velocidade ela sai voando girando (na velocidade que você clicou), a bússola fica ~10s vazia e
 * a agulha volta com uma cor diferente. Com "reduzir animações" do sistema, nada disso roda (um
 * clique só troca a cor). Tudo é desenhado pelo JS (um transform por quadro): sem rastro.
 */
export function EmptyState() {
  const logoRef = useRef<SVGSVGElement | null>(null);
  const needleRef = useRef<SVGGElement | null>(null);
  const [colorIndex, setColorIndex] = useState(0);

  useEffect(() => {
    const logo = logoRef.current;
    const needle = needleRef.current;
    if (!logo || !needle) return;
    const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

    if (reduced) {
      // Sem animação: um clique só troca a cor, sem giro nem voo.
      const onClick = () => setColorIndex((i) => (i + 1) % PALETTE.length);
      needle.addEventListener("click", onClick);
      return () => needle.removeEventListener("click", onClick);
    }

    let mode: Mode = "follow";
    const spring: NeedleState = { angle: 0, velocity: 0 };
    let target = 0; // ângulo em direção ao mouse (modo "seguir")
    let spin = 0; // velocidade de giro acumulada (graus/quadro)
    let angle = 0; // ângulo atual da agulha enquanto gira/voa
    let x = 0;
    let y = 0; // deslocamento da agulha durante o voo
    let vx = 0;
    let vy = 0; // direção do voo
    let frame: number | null = null;
    let goneTimer: ReturnType<typeof setTimeout> | undefined;

    const draw = (transform: string) => {
      needle.style.transform = transform;
    };

    const tick = () => {
      frame = null;
      if (mode === "follow") {
        const next = stepNeedle(spring, target);
        spring.angle = next.angle;
        spring.velocity = next.velocity;
        draw(`rotate(${next.angle}deg)`);
        if (!next.resting) run();
        return;
      }
      if (mode === "spin") {
        spin *= SPIN_FRICTION;
        angle += spin;
        draw(`rotate(${angle}deg)`);
        if (spin >= FLING_SPEED) {
          mode = "fling";
          // Arremesso: sempre para cima, com um lado sorteado (cada voo é um pouco diferente).
          vx = (Math.random() * 2 - 1) * 6;
          vy = -(4 + Math.random() * 3);
        } else if (spin < SPIN_MIN) {
          // Parou de clicar: volta a seguir o mouse de onde a agulha ficou.
          mode = "follow";
          spring.angle = angle;
          spring.velocity = 0;
        }
        run();
        return;
      }
      if (mode === "fling") {
        angle += spin; // continua girando na velocidade que foi clicada
        x += vx;
        y += vy;
        draw(`translate(${x}px, ${y}px) rotate(${angle}deg)`);
        if (Math.abs(x) > OFF_SCREEN || Math.abs(y) > OFF_SCREEN) {
          mode = "gone";
          needle.style.opacity = "0";
          goneTimer = setTimeout(() => {
            // Volta ao centro, parada, com a próxima cor.
            x = 0;
            y = 0;
            spin = 0;
            angle = 0;
            spring.angle = 0;
            spring.velocity = 0;
            draw("rotate(0deg)");
            needle.style.opacity = "1";
            mode = "follow";
            setColorIndex((i) => (i + 1) % PALETTE.length);
          }, 10_000);
          return; // "gone": o loop para até o timer trazer a agulha de volta
        }
        run();
        return;
      }
    };

    const run = () => {
      if (frame === null) frame = requestAnimationFrame(tick);
    };

    const onMove = (event: PointerEvent) => {
      if (mode !== "follow") return; // girando/voando: o mouse não interfere
      const box = logo.getBoundingClientRect();
      const center = { x: box.left + box.width / 2, y: box.top + box.height / 2 };
      target = needleAngle(center, { x: event.clientX, y: event.clientY });
      run();
    };
    const onClick = () => {
      if (mode === "fling" || mode === "gone") return;
      mode = "spin";
      spin += SPIN_KICK; // cada clique acelera mais
      run();
    };

    window.addEventListener("pointermove", onMove);
    needle.addEventListener("click", onClick);
    return () => {
      window.removeEventListener("pointermove", onMove);
      needle.removeEventListener("click", onClick);
      if (frame !== null) cancelAnimationFrame(frame);
      clearTimeout(goneTimer);
    };
  }, []);

  return (
    <div className="empty-state">
      <svg
        ref={logoRef}
        className="empty-logo"
        viewBox="0 0 128 128"
        width="150"
        height="150"
        style={{ "--needle-color": PALETTE[colorIndex] } as CSSProperties}
        aria-hidden="true"
      >
        <circle className="empty-ring" cx="64" cy="64" r="44" />
        {[
          [64, 20],
          [108, 64],
          [64, 108],
          [20, 64],
        ].map(([cx, cy], i) => (
          <circle key={i} className="empty-node" cx={cx} cy={cy} r="9" />
        ))}
        <g ref={needleRef} className="empty-needle">
          <path d="M89 39 L73 73 L55 55 Z" fill="var(--needle-color)" />
          <path d="M39 89 L55 55 L73 73 Z" fill="var(--needle-color)" fillOpacity="0.45" />
          <circle
            cx="64"
            cy="64"
            r="5.5"
            fill="#0d1117"
            stroke="var(--needle-color)"
            strokeWidth="3"
          />
        </g>
      </svg>
      <div className="empty-name">
        <b>Net</b>Pilot
      </div>
      <p className="empty-hint">Digite um IP na barra de cima ou use “+ PowerShell”.</p>
    </div>
  );
}

/**
 * Som da abertura: "tic-tic-tic" desacelerando enquanto a agulha da bússola gira, e um "ding"
 * suave quando ela assenta. Gerado na hora (Web Audio): sem arquivo de áudio, nada vem de fora.
 * Vem ligado; só deste computador.
 */
const KEY = "rumvex.splashSound";

export function splashSoundEnabled(): boolean {
  try {
    return localStorage.getItem(KEY) !== "off";
  } catch {
    return true;
  }
}

export function setSplashSoundEnabled(on: boolean): void {
  try {
    localStorage.setItem(KEY, on ? "on" : "off");
  } catch {
    // Sem armazenamento: vale só até fechar o app.
  }
}

/** Acompanha a animação (Splash.css): a agulha começa a girar em 1,1 s e assenta perto de 2,4 s. */
export const NEEDLE_START = 1.15;
export const NEEDLE_SETTLE = 2.2;
export const DING_AT = 2.35;
const TICKS = 9;

/**
 * Momentos (s) dos tics: cada intervalo maior que o anterior, como a agulha perdendo força.
 * O primeiro em `start`, o último em `end`.
 */
export function tickTimes(start = NEEDLE_START, end = NEEDLE_SETTLE, count = TICKS): number[] {
  if (count < 2) return [start];
  // Intervalos crescendo em progressão geométrica (razão 1,25), normalizados para caber.
  const ratio = 1.25;
  const gaps = Array.from({ length: count - 1 }, (_, i) => ratio ** i);
  const total = gaps.reduce((a, b) => a + b, 0);
  const times = [start];
  let t = start;
  for (const gap of gaps) {
    t += (gap / total) * (end - start);
    times.push(t);
  }
  return times;
}

/** Volume geral: baixo de propósito (o app abre em sala de NOC). */
const VOLUME = 0.35;

/**
 * Toca o som. Devolve a função que para (abertura pulada). Se o webview não deixar tocar sem
 * um clique antes, fica em silêncio: o som nunca atrapalha a abertura.
 */
export function playSplashSound(): () => void {
  let ctx: AudioContext;
  try {
    ctx = new AudioContext();
  } catch {
    return () => undefined;
  }
  const stop = () => void ctx.close().catch(() => undefined);
  try {
    const master = ctx.createGain();
    master.gain.value = VOLUME;
    master.connect(ctx.destination);
    const now = ctx.currentTime;

    // Tic: estalo curto de ruído filtrado (o clique do aro de uma bússola).
    const noise = ctx.createBuffer(1, Math.ceil(ctx.sampleRate * 0.03), ctx.sampleRate);
    const data = noise.getChannelData(0);
    for (let i = 0; i < data.length; i++) data[i] = Math.random() * 2 - 1;
    tickTimes().forEach((at, i) => {
      const src = ctx.createBufferSource();
      src.buffer = noise;
      const band = ctx.createBiquadFilter();
      band.type = "bandpass";
      band.frequency.value = 3200;
      band.Q.value = 4;
      const gain = ctx.createGain();
      const start = now + at;
      // Os últimos tics mais fracos: a agulha chegando.
      const peak = 0.5 * (1 - (i / TICKS) * 0.5);
      gain.gain.setValueAtTime(0, start);
      gain.gain.linearRampToValueAtTime(peak, start + 0.001);
      gain.gain.exponentialRampToValueAtTime(0.001, start + 0.025);
      src.connect(band).connect(gain).connect(master);
      src.start(start);
      src.stop(start + 0.03);
    });

    // Ding: duas notas puras (Mi e Si agudos), sumindo devagar.
    for (const [freq, level] of [
      [1318.5, 0.22],
      [1975.5, 0.08],
    ] as const) {
      const osc = ctx.createOscillator();
      osc.type = "sine";
      osc.frequency.value = freq;
      const gain = ctx.createGain();
      const start = now + DING_AT;
      gain.gain.setValueAtTime(0, start);
      gain.gain.linearRampToValueAtTime(level, start + 0.008);
      gain.gain.exponentialRampToValueAtTime(0.0005, start + 1.2);
      osc.connect(gain).connect(master);
      osc.start(start);
      osc.stop(start + 1.25);
    }

    // Fecha sozinho depois do ding (libera o áudio do sistema).
    const done = window.setTimeout(stop, (DING_AT + 1.4) * 1000);
    void ctx.resume().catch(() => undefined);
    return () => {
      window.clearTimeout(done);
      stop();
    };
  } catch {
    stop();
    return () => undefined;
  }
}

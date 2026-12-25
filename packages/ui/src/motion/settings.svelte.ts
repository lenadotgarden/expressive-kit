import {
  type LinearEasing,
  MOTION_SCHEMES,
  type MotionSchemeName,
  type MotionTokenName,
  paceSpring,
  reducedMotionScheme,
  type SpringSpec,
  springToLinear,
  TOKEN_NAMES,
} from './spring';

export type ReduceSetting = 'system' | 'on' | 'off';
export const SPEED_MIN = 0.25;
export const SPEED_MAX = 2;

const clampSpeed = (v: number) => (Number.isFinite(v) ? Math.min(SPEED_MAX, Math.max(SPEED_MIN, v)) : 1);
const linearCache = new Map<string, LinearEasing>();
function cachedLinear(spec: SpringSpec): LinearEasing {
  const key = `${spec.dampingRatio}:${spec.stiffness}`;
  let hit = linearCache.get(key);
  if (!hit) {
    hit = springToLinear(spec);
    linearCache.set(key, hit);
  }
  return hit;
}

/** Reactive global motion preferences (animation speed, scheme, reduced motion, haptics). */
export class MotionSettings {
  scheme = $state<MotionSchemeName>('expressive');
  speed = $state(1);
  reduce = $state<ReduceSetting>('system');
  haptics = $state(true);
  /** Mirrors `prefers-reduced-motion: reduce` (updated by initMotion). */
  systemReduced = $state(false);
  reduced = $derived(this.reduce === 'on' || (this.reduce === 'system' && this.systemReduced));

  setSpeed(v: number): void {
    this.speed = clampSpeed(v);
  }

  /** The spring that is really used for a token: scheme, then reduced-motion (no overshoot), then pace. */
  spring(token: MotionTokenName): SpringSpec {
    let scheme = MOTION_SCHEMES[this.scheme];
    if (this.reduced) scheme = reducedMotionScheme(scheme);
    return paceSpring(scheme[token], this.speed);
  }

  /** CSS easing + duration for a token under the current settings. */
  linear(token: MotionTokenName): LinearEasing {
    return cachedLinear(this.spring(token));
  }

  /** Custom properties for every token (`--m3e-motion-fast-spatial-easing` ...). */
  cssVars(): Record<string, string> {
    const out: Record<string, string> = {};
    for (const name of TOKEN_NAMES) {
      const kebab = name.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`);
      const { easing, durationMs } = this.linear(name);
      out[`--m3e-motion-${kebab}-easing`] = easing;
      out[`--m3e-motion-${kebab}-duration`] = `${durationMs}ms`;
    }
    return out;
  }
}

export const motion = new MotionSettings();

const STORAGE_KEY = 'kit.motion';
let started = false;

/**
 * Wire the settings to the document: custom properties, `data-motion`, persistence and the system
 * preference. Call once at app start (idempotent). Returns a disposer.
 */
export function initMotion(opts: { storageKey?: string; root?: HTMLElement } = {}): () => void {
  if (typeof document === 'undefined' || started) return () => {};
  started = true;
  const key = opts.storageKey ?? STORAGE_KEY;
  const root = opts.root ?? document.documentElement;
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? 'null');
    if (saved) {
      if (saved.scheme === 'expressive' || saved.scheme === 'standard') motion.scheme = saved.scheme;
      if (typeof saved.speed === 'number') motion.setSpeed(saved.speed);
      if (saved.reduce === 'system' || saved.reduce === 'on' || saved.reduce === 'off')
        motion.reduce = saved.reduce;
      if (typeof saved.haptics === 'boolean') motion.haptics = saved.haptics;
    }
  } catch {
    /* ignore corrupt storage */
  }
  const mq = matchMedia('(prefers-reduced-motion: reduce)');
  motion.systemReduced = mq.matches;
  const onMq = () => {
    motion.systemReduced = mq.matches;
  };
  mq.addEventListener('change', onMq);
  const stop = $effect.root(() => {
    $effect(() => {
      for (const [k, v] of Object.entries(motion.cssVars())) root.style.setProperty(k, v);
      root.dataset.motion = motion.reduced ? 'reduced' : 'full';
      root.dataset.motionScheme = motion.scheme;
      root.style.setProperty('--kit-motion-speed', String(motion.speed));
      try {
        localStorage.setItem(
          key,
          JSON.stringify({
            scheme: motion.scheme,
            speed: motion.speed,
            reduce: motion.reduce,
            haptics: motion.haptics,
          }),
        );
      } catch {
        /* storage unavailable */
      }
    });
  });
  return () => {
    stop();
    mq.removeEventListener('change', onMq);
    started = false;
  };
}

import { prng } from '../motion/actions';
import { motion } from '../motion/settings.svelte';
import { animateSpring } from '../motion/waapi';
import { type MaterialShapeName, shapeStatic } from '../shapes/morph';

export interface BurstOptions {
  count?: number;
  /** px travelled by the particles. */
  radius?: number;
  /** CSS colours, cycled. */
  colors?: string[];
  shapes?: MaterialShapeName[];
  /** px */
  size?: number;
  seed?: number;
}

const SHAPES: MaterialShapeName[] = [
  'Circle',
  'Cookie4Sided',
  'Sunny',
  'Pentagon',
  'Clover4Leaf',
  'SoftBurst',
  'Flower',
  'Gem',
];

/** Angles/distances/sizes of a burst: pure, so it can be tested. */
export function burstPlan(
  count: number,
  radius: number,
  size: number,
  seed = 1,
): Array<{ angle: number; dist: number; size: number; spin: number }> {
  const rnd = prng(seed);
  return Array.from({ length: count }, (_, i) => ({
    angle: (i / count) * Math.PI * 2 + (rnd() - 0.5) * 0.5,
    dist: radius * (0.7 + rnd() * 0.5),
    size: size * (0.6 + rnd() * 0.8),
    spin: (rnd() - 0.5) * 240,
  }));
}

/**
 * Shape-particle celebration (no confetti): Material shapes fly out of the centre of `host` on a spring and
 * fade. Always cancellable (returns a disposer), < 600 ms, a no-op under reduced motion.
 */
export function burst(host: HTMLElement, opts: BurstOptions = {}): () => void {
  if (motion.reduced) return () => {};
  const {
    count = 10,
    radius = 56,
    size = 10,
    colors = ['var(--md-sys-color-primary)', 'var(--md-sys-color-tertiary)', 'var(--md-sys-color-secondary)'],
    shapes = SHAPES,
    seed = Date.now() % 9973,
  } = opts;
  const plan = burstPlan(count, radius, size, seed);
  const made: HTMLElement[] = [];
  const anims: Animation[] = [];
  plan.forEach((p, i) => {
    const el = document.createElement('span');
    el.className = 'kit-particle';
    el.setAttribute('aria-hidden', 'true');
    el.style.cssText = `width:${p.size}px;height:${p.size}px;color:${colors[i % colors.length]}`;
    el.innerHTML = `<svg viewBox="0 0 1 1" width="100%" height="100%"><path d="${shapeStatic(shapes[i % shapes.length]!)}" fill="currentColor"/></svg>`;
    host.append(el);
    made.push(el);
    const dx = Math.cos(p.angle) * p.dist;
    const dy = Math.sin(p.angle) * p.dist;
    const travel = animateSpring(
      el,
      [
        { translate: '0 0', scale: 0.2, rotate: '0deg', opacity: 1 },
        { translate: `${dx}px ${dy}px`, scale: 1, rotate: `${p.spin}deg`, opacity: 1 },
      ],
      'defaultSpatial',
      { fill: 'forwards' },
    );
    const fade = el.animate?.([{ opacity: 1 }, { opacity: 1, offset: 0.55 }, { opacity: 0 }], {
      duration: 520 / motion.speed,
      fill: 'forwards',
    });
    if (travel) anims.push(travel);
    if (fade) anims.push(fade);
  });
  let done = false;
  const cleanup = () => {
    if (done) return;
    done = true;
    for (const a of anims) a.cancel();
    for (const e of made) e.remove();
  };
  setTimeout(cleanup, 600 / motion.speed + 40);
  return cleanup;
}

export interface FloatChipOptions {
  /** Element the chip flies to (e.g. a progress bar); it fades out on arrival. Default: straight up. */
  to?: HTMLElement | null;
  /** Visual tone. */
  tone?: 'primary' | 'tertiary';
}

/** Start and end offsets (px, relative to the origin) of a floating chip; pure so it can be tested. */
export function floatPlan(
  from: { x: number; y: number },
  to?: { x: number; y: number } | null,
): { dx: number; dy: number } {
  if (!to) return { dx: 0, dy: -72 };
  // never travel less than a short hop, so the motion still reads when the bar is right above
  const dy = to.y - from.y;
  return { dx: to.x - from.x, dy: Math.abs(dy) < 40 ? -40 : dy };
}

/**
 * "+10": a pill spawns at `host`, springs up (or to `to`) and is absorbed. Lives on <body> so no
 * ancestor clips it; < 600 ms; under reduced motion it only fades. Returns a disposer.
 */
export function floatChip(host: HTMLElement, text: string, opts: FloatChipOptions = {}): () => void {
  if (typeof document === 'undefined') return () => {};
  const r = host.getBoundingClientRect();
  const from = { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  const tr = opts.to?.getBoundingClientRect();
  const plan = floatPlan(
    from,
    tr ? { x: tr.left + Math.min(tr.width / 2, 64), y: tr.top + tr.height / 2 } : null,
  );
  const el = document.createElement('span');
  el.className = 'kit-float-chip';
  el.dataset.tone = opts.tone ?? 'primary';
  el.setAttribute('aria-hidden', 'true');
  el.textContent = text;
  el.style.left = `${from.x}px`;
  el.style.top = `${from.y}px`;
  document.body.append(el);
  let anim: Animation | null;
  if (motion.reduced) {
    anim =
      el.animate?.(
        [{ opacity: 0 }, { opacity: 1, offset: 0.2 }, { opacity: 1, offset: 0.7 }, { opacity: 0 }],
        { duration: 700, fill: 'forwards' },
      ) ?? null;
  } else {
    anim = animateSpring(
      el,
      [
        { translate: '-50% -50%', scale: 0.4, opacity: 0 },
        {
          translate: `calc(-50% + ${plan.dx * 0.12}px) calc(-50% - 22px)`,
          scale: 1.08,
          opacity: 1,
          offset: 0.25,
        },
        { translate: `calc(-50% + ${plan.dx}px) calc(-50% + ${plan.dy}px)`, scale: 0.7, opacity: 0 },
      ],
      'defaultSpatial',
      { fill: 'forwards' },
    );
  }
  let done = false;
  const cleanup = () => {
    if (done) return;
    done = true;
    anim?.cancel();
    el.remove();
  };
  setTimeout(cleanup, 900 / motion.speed + 60);
  return cleanup;
}

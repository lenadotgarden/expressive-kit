import type { Action } from 'svelte/action';
import { type HapticKind, haptic } from '../haptics';
import { motion } from './settings.svelte';
import { SpringAnimator } from './spring';
import { animateSpring } from './waapi';

// ---------------------------------------------------------------------------------------------
// press: drives `data-pressed` for pointer and keyboard so CSS can morph shape/scale with springs.
// ---------------------------------------------------------------------------------------------

export interface PressOptions {
  /** Haptic on press start. */
  haptic?: HapticKind | false;
  disabled?: boolean | null;
  /** Keys that count as a press on non-native buttons. Native buttons already click on Enter/Space. */
  keys?: string[];
}

/** Minimum time the pressed state stays visible so a quick tap is still seen. */
export const MIN_PRESS_MS = 110;

export const press: Action<HTMLElement, PressOptions | undefined> = (node, options) => {
  let o: PressOptions = options ?? {};
  let since = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const set = (on: boolean) => {
    clearTimeout(timer);
    if (on) {
      since = performance.now();
      node.setAttribute('data-pressed', '');
      return;
    }
    const wait = Math.max(0, MIN_PRESS_MS - (performance.now() - since));
    timer = setTimeout(() => node.removeAttribute('data-pressed'), wait);
  };
  const blocked = () =>
    o.disabled || node.hasAttribute('disabled') || node.getAttribute('aria-disabled') === 'true';
  const down = (e: PointerEvent) => {
    if (e.button > 0 || blocked()) return;
    set(true);
    if (o.haptic !== false) haptic(o.haptic ?? 'tick');
  };
  const up = () => set(false);
  const keys = () => o.keys ?? [' ', 'Enter'];
  const kdown = (e: KeyboardEvent) => {
    if (!e.repeat && keys().includes(e.key) && !blocked()) set(true);
  };
  const kup = (e: KeyboardEvent) => {
    if (keys().includes(e.key)) set(false);
  };
  node.addEventListener('pointerdown', down, { passive: true });
  node.addEventListener('pointerup', up, { passive: true });
  node.addEventListener('pointercancel', up, { passive: true });
  node.addEventListener('pointerleave', up, { passive: true });
  node.addEventListener('keydown', kdown);
  node.addEventListener('keyup', kup);
  node.addEventListener('blur', up);
  return {
    update(next) {
      o = next ?? {};
    },
    destroy() {
      clearTimeout(timer);
      node.removeEventListener('pointerdown', down);
      node.removeEventListener('pointerup', up);
      node.removeEventListener('pointercancel', up);
      node.removeEventListener('pointerleave', up);
      node.removeEventListener('keydown', kdown);
      node.removeEventListener('keyup', kup);
      node.removeEventListener('blur', up);
      node.removeAttribute('data-pressed');
    },
  };
};

// ---------------------------------------------------------------------------------------------
// ripple: M3 Expressive "sparkle" ripple. A soft expanding wave plus a few twinkling specks.
// The layer clips itself (the host keeps overflow visible so its 48px hit area is not clipped).
// ---------------------------------------------------------------------------------------------

export interface RippleOptions {
  disabled?: boolean | null;
  /** Always start at the centre (icon buttons, checkboxes). */
  centered?: boolean;
  /** Number of specks (0 disables the sparkle and leaves a plain ripple). */
  sparks?: number;
}

/** Deterministic PRNG (mulberry32) so the sparkle pattern is testable. */
export function prng(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Sparkle specks inside a unit circle: [x, y, delay 0..1, size px]. */
export function sparkPattern(count: number, seed: number): Array<[number, number, number, number]> {
  const rnd = prng(seed);
  return Array.from({ length: count }, () => {
    const r = Math.sqrt(rnd()) * 0.92;
    const a = rnd() * Math.PI * 2;
    return [0.5 + (Math.cos(a) * r) / 2, 0.5 + (Math.sin(a) * r) / 2, rnd(), 2 + rnd() * 2] as [
      number,
      number,
      number,
      number,
    ];
  });
}

/** Distance from (x,y) to the farthest corner: the radius needed to cover the host. */
export const coverRadius = (x: number, y: number, w: number, h: number): number =>
  Math.hypot(Math.max(x, w - x), Math.max(y, h - y));

export const RIPPLE_MS = 520;

export const ripple: Action<HTMLElement, RippleOptions | undefined> = (node, options) => {
  let o: RippleOptions = options ?? {};
  let layer: HTMLSpanElement | null = null;
  let seed = 7;
  const getLayer = () => {
    if (layer?.isConnected) return layer;
    layer = document.createElement('span');
    layer.className = 'kit-ripple-layer';
    layer.setAttribute('aria-hidden', 'true');
    node.append(layer);
    return layer;
  };
  const down = (e: PointerEvent) => {
    if (o.disabled || e.button > 0 || motion.reduced) return;
    if (node.hasAttribute('disabled') || node.getAttribute('aria-disabled') === 'true') return;
    const r = node.getBoundingClientRect();
    const x = o.centered ? r.width / 2 : e.clientX - r.left;
    const y = o.centered ? r.height / 2 : e.clientY - r.top;
    const radius = coverRadius(x, y, r.width, r.height);
    const d = radius * 2;
    const host = getLayer();
    const wave = document.createElement('span');
    wave.className = 'kit-ripple';
    wave.style.cssText = `width:${d}px;height:${d}px;left:${x - radius}px;top:${y - radius}px`;
    host.append(wave);
    const dur = RIPPLE_MS / motion.speed;
    const anim = wave.animate?.(
      [
        { scale: 0.15, opacity: 0 },
        { scale: 0.55, opacity: 1, offset: 0.25 },
        { scale: 1, opacity: 0.8, offset: 0.6 },
        { scale: 1, opacity: 0 },
      ],
      { duration: dur, easing: 'cubic-bezier(.2,0,0,1)', fill: 'both' },
    );
    const specks = o.sparks ?? 9;
    for (const [sx, sy, delay, size] of sparkPattern(specks, seed++)) {
      const s = document.createElement('span');
      s.className = 'kit-spark';
      s.style.cssText = `left:${sx * 100}%;top:${sy * 100}%;width:${size}px;height:${size}px`;
      wave.append(s);
      s.animate?.(
        [
          { opacity: 0, scale: 0.2 },
          { opacity: 1, scale: 1, offset: 0.4 },
          { opacity: 0, scale: 0.4 },
        ],
        { duration: dur * 0.55, delay: dur * 0.12 + delay * dur * 0.3, easing: 'ease-out', fill: 'both' },
      );
    }
    const done = () => wave.remove();
    if (anim) anim.finished.then(done, done);
    else setTimeout(done, dur);
  };
  node.addEventListener('pointerdown', down, { passive: true });
  return {
    update(next) {
      o = next ?? {};
    },
    destroy() {
      node.removeEventListener('pointerdown', down);
      layer?.remove();
    },
  };
};

// ---------------------------------------------------------------------------------------------
// stagger: children enter one after another (delay capped so long lists do not drag on).
// ---------------------------------------------------------------------------------------------

export interface StaggerOptions {
  /** ms between children before the speed multiplier. */
  step?: number;
  /** Children beyond this index start together with the last staggered one. */
  cap?: number;
  /** Start offset in px along `axis`. */
  distance?: number;
  axis?: 'x' | 'y';
  /** Change this value to replay the entrance. */
  key?: unknown;
  /** Only children matching this selector (default: direct children). */
  selector?: string;
}

export function staggerDelays(count: number, step = 30, cap = 10): number[] {
  return Array.from({ length: count }, (_, i) => Math.min(i, cap) * step);
}

export const stagger: Action<HTMLElement, StaggerOptions | undefined> = (node, options) => {
  let o: StaggerOptions = options ?? {};
  let anims: Animation[] = [];
  const run = () => {
    for (const a of anims) a.cancel();
    anims = [];
    if (motion.reduced) return;
    const kids = Array.from(
      o.selector
        ? node.querySelectorAll<HTMLElement>(o.selector)
        : (node.children as HTMLCollectionOf<HTMLElement>),
    );
    const delays = staggerDelays(kids.length, (o.step ?? 30) / motion.speed, o.cap ?? 10);
    const dist = o.distance ?? 18;
    kids.forEach((el, i) => {
      const from = o.axis === 'x' ? `${dist}px 0` : `0 ${dist}px`;
      const a = animateSpring(
        el,
        [
          { translate: from, opacity: 0 },
          { translate: '0 0', opacity: 1 },
        ],
        'defaultSpatial',
        {
          delay: delays[i],
          fill: 'backwards',
          flourish: true,
        },
      );
      if (a) anims.push(a);
    });
  };
  run();
  return {
    update(next) {
      const keyChanged = next?.key !== o.key;
      o = next ?? {};
      if (keyChanged) run();
    },
    destroy() {
      for (const a of anims) a.cancel();
    },
  };
};

// ---------------------------------------------------------------------------------------------
// magnetic: the element leans toward a fine pointer when it gets close (optional garnish).
// ---------------------------------------------------------------------------------------------

export interface MagneticOptions {
  strength?: number;
  radius?: number;
}

export const magnetic: Action<HTMLElement, MagneticOptions | undefined> = (node, options) => {
  if (typeof matchMedia === 'undefined' || !matchMedia('(hover: hover) and (pointer: fine)').matches)
    return {};
  let o = options ?? {};
  const set = (x: number, y: number) => {
    node.style.translate = x === 0 && y === 0 ? '' : `${x.toFixed(2)}px ${y.toFixed(2)}px`;
  };
  let cx = 0;
  let cy = 0;
  const ax = new SpringAnimator(motion.spring('fastSpatial'), 0, (v) => {
    cx = v;
    set(cx, cy);
  });
  const ay = new SpringAnimator(motion.spring('fastSpatial'), 0, (v) => {
    cy = v;
    set(cx, cy);
  });
  const move = (e: PointerEvent) => {
    if (motion.reduced) return;
    const r = node.getBoundingClientRect();
    const dx = e.clientX - (r.left + r.width / 2) + cx;
    const dy = e.clientY - (r.top + r.height / 2) + cy;
    const radius = o.radius ?? 80;
    const dist = Math.hypot(dx, dy);
    const k = dist < radius + Math.max(r.width, r.height) / 2 ? (o.strength ?? 0.2) : 0;
    ax.setSpec(motion.spring('fastSpatial'));
    ay.setSpec(motion.spring('fastSpatial'));
    ax.to(dx * k);
    ay.to(dy * k);
  };
  const leave = () => {
    ax.to(0);
    ay.to(0);
  };
  window.addEventListener('pointermove', move, { passive: true });
  node.addEventListener('pointerleave', leave);
  return {
    update(next) {
      o = next ?? {};
    },
    destroy() {
      window.removeEventListener('pointermove', move);
      node.removeEventListener('pointerleave', leave);
      ax.stop();
      ay.stop();
      node.style.translate = '';
    },
  };
};

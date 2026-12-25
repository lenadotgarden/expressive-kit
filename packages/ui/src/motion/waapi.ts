import { motion } from './settings.svelte';
import type { MotionTokenName } from './spring';

export interface SpringAnimateOptions {
  delay?: number;
  fill?: FillMode;
  composite?: CompositeOperation;
  /** A decorative overshoot / flourish: skipped entirely under reduced motion. */
  flourish?: boolean;
  /** Initial velocity is not representable in a fixed curve; use SpringAnimator for gestures. */
  id?: string;
}

/**
 * Animate with a spring-derived `linear()` easing through WAAPI. Returns the (cancellable) Animation
 * or null when nothing was started (reduced-motion flourish, no WAAPI). Always cancel on teardown.
 */
export function animateSpring(
  el: Element,
  keyframes: Keyframe[] | PropertyIndexedKeyframes,
  token: MotionTokenName = 'fastSpatial',
  opts: SpringAnimateOptions = {},
): Animation | null {
  if (typeof el.animate !== 'function') return null;
  if (opts.flourish && motion.reduced) return null;
  const { easing, durationMs } = motion.linear(token);
  return el.animate(keyframes, {
    duration: durationMs,
    easing,
    delay: opts.delay ?? 0,
    fill: opts.fill ?? 'both',
    composite: opts.composite,
    id: opts.id,
  });
}

/** Duration in ms of a token right now (for timers that must match a CSS transition). */
export const tokenDuration = (token: MotionTokenName): number => motion.linear(token).durationMs;

/** Run `fn` when the animation settles, tolerant of cancel(). */
export function whenDone(a: Animation | null, fn: () => void): void {
  if (!a) {
    fn();
    return;
  }
  a.finished.then(fn, () => {});
}

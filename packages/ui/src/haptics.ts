import { motion } from './motion/settings.svelte';

export type HapticKind = 'tick' | 'light' | 'confirm' | 'heavy' | 'success' | 'error';
export type HapticBackend = (kind: HapticKind) => void;

const PATTERNS: Record<HapticKind, number | number[]> = {
  tick: 6,
  light: 12,
  confirm: [10, 30, 14],
  heavy: 40,
  success: [12, 40, 12, 40, 24],
  error: [30, 40, 30],
};

let backend: HapticBackend | null = null;

/** Replace the default `navigator.vibrate` backend (e.g. with the Tauri haptics plugin on iOS). */
export function setHapticsBackend(b: HapticBackend | null): void {
  backend = b;
}

function webBackend(kind: HapticKind): void {
  if (typeof navigator !== 'undefined' && typeof navigator.vibrate === 'function')
    navigator.vibrate(PATTERNS[kind] as never);
}

/** Fire a haptic. No-op when disabled, under reduced motion, on desktop, or on iOS Safari (no vibrate). */
export function haptic(kind: HapticKind): void {
  if (!motion.haptics || motion.reduced) return;
  try {
    (backend ?? webBackend)(kind);
  } catch {
    /* haptics are always optional */
  }
}

export const haptics = {
  tick: () => haptic('tick'),
  light: () => haptic('light'),
  confirm: () => haptic('confirm'),
  heavy: () => haptic('heavy'),
  success: () => haptic('success'),
  error: () => haptic('error'),
};

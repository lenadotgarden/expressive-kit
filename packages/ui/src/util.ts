/** Small shared helpers. */
export const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));
export const lerp = (a: number, b: number, t: number): number => a + (b - a) * t;
export const cx = (...parts: Array<string | false | null | undefined>): string =>
  parts.filter(Boolean).join(' ');

let counter = 0;
/** Unique ids for aria wiring when `$props.id()` is not available (non-component code). */
export const uid = (prefix = 'l'): string => `${prefix}-${(++counter).toString(36)}`;

/** Rubber band: resistance past the limit, like iOS overscroll. */
export function rubber(distance: number, dimension: number, k = 0.55): number {
  return (1 - 1 / ((distance * k) / dimension + 1)) * dimension;
}

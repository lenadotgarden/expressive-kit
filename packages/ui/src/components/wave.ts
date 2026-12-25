/** Polyline approximating a sine wave: x0..x1, centre line cy, amplitude, wavelength, phase in wavelengths. */
export function wavePath(x0: number, x1: number, cy: number, amp: number, wl: number, phase: number): string {
  // A NaN anywhere (a width read mid-layout, a bad phase) used to spin this loop until the string overflowed.
  if (![x0, x1, cy, amp, wl, phase].every(Number.isFinite) || wl <= 0) return '';
  if (x1 <= x0) return '';
  if (amp < 0.05) return `M${x0.toFixed(2)} ${cy}L${x1.toFixed(2)} ${cy}`;
  const step = Math.max(1.5, wl / 14);
  let d = '';
  const limit = Math.ceil((x1 - x0) / step) + 2;
  for (let x = x0, n = 0; n <= limit; x += step, n++) {
    const xx = Math.min(x, x1);
    const y = cy + amp * Math.sin((xx / wl - phase) * Math.PI * 2);
    d += `${d ? 'L' : 'M'}${xx.toFixed(1)} ${y.toFixed(2)}`;
    if (xx >= x1) break;
  }
  return d;
}

/** Closed-ish wavy ring: radius r modulated by `amp` with `n` waves, from angle a0 to a1 (radians, 0 = top). */
export function ringPath(
  cx: number,
  cy: number,
  r: number,
  amp: number,
  n: number,
  phase: number,
  a0: number,
  a1: number,
): string {
  const sweep = a1 - a0;
  if (sweep <= 0.001) return '';
  const steps = Math.max(8, Math.ceil((sweep / (Math.PI * 2)) * n * 14));
  let d = '';
  for (let i = 0; i <= steps; i++) {
    const a = a0 + (sweep * i) / steps;
    const rr = r + amp * Math.sin(a * n - phase * Math.PI * 2);
    const x = cx + rr * Math.sin(a);
    const y = cy - rr * Math.cos(a);
    d += `${i ? 'L' : 'M'}${x.toFixed(2)} ${y.toFixed(2)}`;
  }
  return d;
}

/** M3E: amplitude is 0 at <= 10 % and >= 95 %, full in between. */
export const waveAmplitude = (progress: number): number => (progress <= 0.1 || progress >= 0.95 ? 0 : 1);

/**
 * spring.ts
 * ---------------------------------------------------------------------------
 * Material 3 Expressive motion physics for the web (the kit reference).
 *
 *  - Exact spring tokens of the `expressive` and `standard` MotionSchemes,
 *    copied from androidx.compose.material3.tokens.{Expressive,Standard}MotionTokens
 *    (androidx-main, fetched 2026-12-19):
 *    https://github.com/androidx/androidx/blob/androidx-main/compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/tokens/ExpressiveMotionTokens.kt
 *    https://github.com/androidx/androidx/blob/androidx-main/compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/tokens/StandardMotionTokens.kt
 *    Same numbers in the Android Views docs:
 *    https://github.com/material-components/material-components-android/blob/master/docs/theming/Motion.md
 *  - A closed-form damped-spring solver (mass = 1, like Compose `spring()`:
 *    c = 2 * zeta * sqrt(k)).
 *  - springToLinear(): spring -> CSS `linear()` easing string + duration, for
 *    CSS transitions / WAAPI (`el.animate(kf, { easing, duration })`).
 *  - SpringAnimator: tiny rAF driver with velocity-preserving retargeting
 *    (what CSS linear() cannot do: interruptions and gestures).
 *
 * Typed port for @kit/ui. Zero dependencies, framework free (tests in tests/spring.test.ts).
 */

// ---------------------------------------------------------------------------
// 1. Tokens
// ---------------------------------------------------------------------------

/** Compose-style spring: dampingRatio (zeta) + stiffness (k, N/m with mass 1). */
export interface SpringSpec {
  readonly dampingRatio: number;
  readonly stiffness: number;
}

export type MotionSpeed = 'fast' | 'default' | 'slow';
export type MotionKind = 'spatial' | 'effects';
export type MotionSchemeName = 'expressive' | 'standard';
/** e.g. 'fastSpatial', 'defaultEffects', 'slowSpatial' (names used by Compose MotionScheme). */
export type MotionTokenName = `${MotionSpeed}${'Spatial' | 'Effects'}`;
export type MotionScheme = Readonly<Record<MotionTokenName, SpringSpec>>;

const s = (dampingRatio: number, stiffness: number): SpringSpec => Object.freeze({ dampingRatio, stiffness });

/**
 * Expressive scheme: bouncy spatial springs (zeta 0.6 - 0.8), no-overshoot effects.
 * Compose: MotionScheme.expressive(); MaterialExpressiveTheme defaults to it.
 */
export const EXPRESSIVE: MotionScheme = Object.freeze({
  fastSpatial: s(0.6, 800),
  defaultSpatial: s(0.8, 380),
  slowSpatial: s(0.8, 200),
  fastEffects: s(1.0, 3800),
  defaultEffects: s(1.0, 1600),
  slowEffects: s(1.0, 800),
});

/**
 * Standard scheme: functional, a little overshoot (zeta 0.9), same effects springs.
 * Compose: MotionScheme.standard(); MaterialTheme default.
 */
export const STANDARD: MotionScheme = Object.freeze({
  fastSpatial: s(0.9, 1400),
  defaultSpatial: s(0.9, 700),
  slowSpatial: s(0.9, 300),
  fastEffects: s(1.0, 3800),
  defaultEffects: s(1.0, 1600),
  slowEffects: s(1.0, 800),
});

export const MOTION_SCHEMES: Readonly<Record<MotionSchemeName, MotionScheme>> = {
  expressive: EXPRESSIVE,
  standard: STANDARD,
};

/**
 * The official "web conversion table" from m3.material.io (cubic-bezier + duration).
 * https://m3.material.io/styles/motion/overview/specs  ("Web: Convert springs to curves")
 * Kept only for comparison: a single cubic-bezier cannot represent more than one overshoot
 * and cannot be retargeted, so prefer springToLinear() / SpringAnimator.
 */
export const OFFICIAL_WEB_CURVES: Readonly<
  Record<
    `${MotionSchemeName}.${MotionTokenName}`,
    { bezier: readonly [number, number, number, number]; durationMs: number }
  >
> = {
  'expressive.fastSpatial': { bezier: [0.42, 1.67, 0.21, 0.9], durationMs: 350 },
  'expressive.defaultSpatial': { bezier: [0.38, 1.21, 0.22, 1.0], durationMs: 500 },
  'expressive.slowSpatial': { bezier: [0.39, 1.29, 0.35, 0.98], durationMs: 650 },
  'expressive.fastEffects': { bezier: [0.31, 0.94, 0.34, 1.0], durationMs: 150 },
  'expressive.defaultEffects': { bezier: [0.34, 0.8, 0.34, 1.0], durationMs: 200 },
  'expressive.slowEffects': { bezier: [0.34, 0.88, 0.34, 1.0], durationMs: 300 },
  'standard.fastSpatial': { bezier: [0.27, 1.06, 0.18, 1.0], durationMs: 350 },
  'standard.defaultSpatial': { bezier: [0.27, 1.06, 0.18, 1.0], durationMs: 500 },
  'standard.slowSpatial': { bezier: [0.27, 1.06, 0.18, 1.0], durationMs: 750 },
  'standard.fastEffects': { bezier: [0.31, 0.94, 0.34, 1.0], durationMs: 150 },
  'standard.defaultEffects': { bezier: [0.34, 0.8, 0.34, 1.0], durationMs: 200 },
  'standard.slowEffects': { bezier: [0.34, 0.88, 0.34, 1.0], durationMs: 300 },
};

export const TOKEN_NAMES: readonly MotionTokenName[] = [
  'fastSpatial',
  'defaultSpatial',
  'slowSpatial',
  'fastEffects',
  'defaultEffects',
  'slowEffects',
];

// ---------------------------------------------------------------------------
// 2. Spring solver (closed form)
// ---------------------------------------------------------------------------

export interface SpringRun {
  /** Position at time t (seconds). */
  x(t: number): number;
  /** Velocity at time t (units / second). */
  v(t: number): number;
  readonly from: number;
  readonly to: number;
  readonly omega0: number; // natural angular frequency sqrt(k/m)
  readonly dampingRatio: number;
  /**
   * Proven upper bound of the motion: |x(t) - to| <= ampX * e^(-rate t) and |v(t)| <= ampV * e^(-rate t) for t >= 0.
   * Lets {@link settleTime} stop scanning once the spring cannot leave the rest band again.
   */
  readonly envelope?: { readonly ampX: number; readonly ampV: number; readonly rate: number };
}

/**
 * Solve m x'' + c x' + k x = 0 around `to`, with m = 1, c = 2*zeta*sqrt(k).
 * Handles under-, critically and over-damped springs. `velocity` is in
 * units/second (same sign convention as position).
 */
export function solveSpring(spec: SpringSpec, from = 0, to = 1, velocity = 0): SpringRun {
  const { dampingRatio: z, stiffness: k } = spec;
  if (!(k > 0)) throw new RangeError('stiffness must be > 0');
  if (!(z >= 0)) throw new RangeError('dampingRatio must be >= 0');
  const w0 = Math.sqrt(k);
  const d0 = from - to;
  let dev: (t: number) => number;
  let dvel: (t: number) => number;
  let envelope: SpringRun['envelope'];

  if (Math.abs(z - 1) < 1e-9) {
    // critically damped: d = e^{-w t} (d0 + (v0 + w d0) t)
    const b = velocity + w0 * d0;
    dev = (t) => Math.exp(-w0 * t) * (d0 + b * t);
    dvel = (t) => Math.exp(-w0 * t) * (b - w0 * (d0 + b * t));
    // t e^(-w0 t / 2) <= 2 / (e w0) < 1 / w0
    envelope = {
      ampX: Math.abs(d0) + Math.abs(b) / w0,
      ampV: 2 * Math.abs(b) + w0 * Math.abs(d0),
      rate: w0 / 2,
    };
  } else if (z < 1) {
    // underdamped: d = e^{-z w t} (A cos wd t + B sin wd t)
    const wd = w0 * Math.sqrt(1 - z * z);
    const a = d0;
    const b = (velocity + z * w0 * d0) / wd;
    dev = (t) => Math.exp(-z * w0 * t) * (a * Math.cos(wd * t) + b * Math.sin(wd * t));
    dvel = (t) => {
      const e = Math.exp(-z * w0 * t);
      const c = Math.cos(wd * t);
      const sn = Math.sin(wd * t);
      return e * (-z * w0 * (a * c + b * sn) + wd * (-a * sn + b * c));
    };
    const amp = Math.hypot(a, b);
    envelope = { ampX: amp, ampV: amp * w0 * (z + Math.sqrt(1 - z * z)), rate: z * w0 };
  } else {
    // overdamped: d = c1 e^{r1 t} + c2 e^{r2 t}
    const q = w0 * Math.sqrt(z * z - 1);
    const r1 = -z * w0 + q;
    const r2 = -z * w0 - q;
    const c2 = (velocity - r1 * d0) / (r2 - r1);
    const c1 = d0 - c2;
    dev = (t) => c1 * Math.exp(r1 * t) + c2 * Math.exp(r2 * t);
    dvel = (t) => c1 * r1 * Math.exp(r1 * t) + c2 * r2 * Math.exp(r2 * t);
    envelope = {
      ampX: Math.abs(c1) + Math.abs(c2),
      ampV: Math.abs(c1 * r1) + Math.abs(c2 * r2),
      rate: -r1, // the slow mode outlives the fast one
    };
  }
  return { x: (t) => to + dev(t), v: dvel, from, to, omega0: w0, dampingRatio: z, envelope };
}

export interface RestOptions {
  /** |x - to| below this counts as arrived (in value units). Default 0.002 (0.2 % of a 0->1 move). */
  restDelta?: number;
  /** |v| below restSpeed * omega0 counts as stopped (omega0 = sqrt(stiffness), so the rule is time-scale invariant). Default 0.002. */
  restSpeed?: number;
  /** Search ceiling in seconds. Default 10. */
  maxSeconds?: number;
}

/**
 * Settling time in seconds: the first instant after which the spring never
 * again leaves the (restDelta, restSpeed*omega0) band. Scans at 1 ms.
 */
export function settleTime(run: SpringRun, opts: RestOptions = {}): number {
  const { restDelta = 0.002, restSpeed = 0.002, maxSeconds = 10 } = opts;
  const dt = 0.001;
  let lastOutside = 0;
  // Past `tail` the envelope is inside the rest band for good: scanning it (10 000 steps by default, two trig
  // evaluations each) made every spring start cost milliseconds, 28 strength rings in a list cost a freeze.
  let limit = maxSeconds;
  const env = run.envelope;
  if (env && env.rate > 0) {
    const need = Math.max(
      Math.log(Math.max(env.ampX, 1e-12) / restDelta),
      Math.log(Math.max(env.ampV, 1e-12) / (restSpeed * run.omega0)),
      0,
    );
    limit = Math.min(maxSeconds, need / env.rate + 2 * dt);
  }
  for (let t = 0; t <= limit; t += dt) {
    if (Math.abs(run.x(t) - run.to) > restDelta || Math.abs(run.v(t)) > restSpeed * run.omega0)
      lastOutside = t;
  }
  return lastOutside + dt;
}

/** Largest excursion past the target as a fraction of the travelled distance (0 if none). */
export function overshootFraction(run: SpringRun, durationSec: number): number {
  const dist = run.to - run.from;
  if (dist === 0) return 0;
  let peak = 0;
  for (let t = 0; t <= durationSec; t += 0.001) peak = Math.max(peak, (run.x(t) - run.to) / dist);
  return Math.max(0, peak);
}

// ---------------------------------------------------------------------------
// 3. Spring -> CSS linear() easing
// ---------------------------------------------------------------------------

export interface LinearEasing {
  /** Full CSS value, e.g. "linear(0, 0.18 3.1%, ..., 1)". Use as `transition-timing-function` / WAAPI `easing`. */
  easing: string;
  /** Settling time in ms; use as the CSS duration / WAAPI `duration`. */
  durationMs: number;
  /** Retained control points: [progress 0..1 of duration, value]. */
  points: ReadonlyArray<readonly [number, number]>;
  /** Peak overshoot as a fraction of the distance (0.12 = 12 % past the target). */
  overshoot: number;
}

export interface LinearOptions extends RestOptions {
  /** Max abs error (value units) allowed by the point simplifier. Default 0.002. */
  tolerance?: number;
  /** Initial velocity in normalised units/second (1 = "the whole distance per second"). Default 0. */
  velocity?: number;
  /** Decimals kept for values. Default 3. */
  valueDigits?: number;
}

/** Ramer-Douglas-Peucker on (t, value) with a vertical-error metric: cheap and exact enough for easing curves. */
function simplify(pts: Array<[number, number]>, eps: number): Array<[number, number]> {
  const keep = new Uint8Array(pts.length);
  keep[0] = keep[pts.length - 1] = 1;
  const stack: Array<[number, number]> = [[0, pts.length - 1]];
  while (stack.length) {
    const [a, b] = stack.pop()!;
    let maxErr = 0;
    let idx = -1;
    const [ta, va] = pts[a];
    const [tb, vb] = pts[b];
    for (let i = a + 1; i < b; i++) {
      const lerp = va + ((pts[i][0] - ta) / (tb - ta)) * (vb - va); // what linear() would draw
      const err = Math.abs(pts[i][1] - lerp);
      if (err > maxErr) {
        maxErr = err;
        idx = i;
      }
    }
    if (idx !== -1 && maxErr > eps) {
      keep[idx] = 1;
      stack.push([a, idx], [idx, b]);
    }
  }
  return pts.filter((_, i) => keep[i]);
}

/**
 * Convert a spring (moving 0 -> 1) into a CSS `linear()` easing + duration.
 *
 * The spring is sampled every ~1/240 s over its settling time, simplified with a
 * vertical tolerance, and the last stop is forced to exactly 1 at 100 % so the
 * property lands precisely on the target. Overshoot is preserved because
 * linear() accepts output values outside 0..1.
 *
 *   const { easing, durationMs } = springToLinear(EXPRESSIVE.fastSpatial);
 *   el.animate({ transform: ['scale(.9)', 'scale(1)'] }, { duration: durationMs, easing });
 *
 * Limit: it is a fixed curve. For interruptible / gesture-driven motion use SpringAnimator.
 */
export function springToLinear(spec: SpringSpec, opts: LinearOptions = {}): LinearEasing {
  const { tolerance = 0.002, velocity = 0, valueDigits = 3 } = opts;
  const run = solveSpring(spec, 0, 1, velocity);
  const T = settleTime(run, opts);
  const n = Math.max(120, Math.ceil(T * 240)); // >= 120 raw samples even for 80 ms effects springs
  const raw: Array<[number, number]> = [];
  for (let i = 0; i <= n; i++) {
    const p = i / n;
    raw.push([p, i === n ? 1 : run.x(p * T)]);
  }
  const pts = simplify(raw, tolerance);
  const q = (v: number, d: number) => Number(v.toFixed(d));
  const rounded = pts.map(([p, v]) => [q(p, 5), q(v, valueDigits)] as const);
  const fmt = (v: number) => (Object.is(v, -0) ? '0' : String(v));
  const stops = rounded.map(([p, v], i) =>
    i === 0 ? fmt(v) : i === rounded.length - 1 ? fmt(v) : `${fmt(v)} ${q(p * 100, 2)}%`,
  );
  return {
    easing: `linear(${stops.join(', ')})`,
    durationMs: Math.round(T * 1000),
    points: rounded,
    overshoot: overshootFraction(run, T),
  };
}

/** Evaluate what a browser would draw for a linear() point list at progress p in 0..1. */
export function evalLinearPoints(points: ReadonlyArray<readonly [number, number]>, p: number): number {
  if (p <= points[0][0]) return points[0][1];
  for (let i = 1; i < points.length; i++) {
    if (p <= points[i][0]) {
      const [p0, v0] = points[i - 1];
      const [p1, v1] = points[i];
      return v0 + ((p - p0) / (p1 - p0)) * (v1 - v0);
    }
  }
  return points[points.length - 1][1];
}

// ---------------------------------------------------------------------------
// 4. Scheme helpers: tokens -> CSS custom properties, reduced motion, pace
// ---------------------------------------------------------------------------

/** kebab-case: fastSpatial -> fast-spatial */
const kebab = (n: string) => n.replace(/[A-Z]/g, (c) => '-' + c.toLowerCase());

/**
 * Emit CSS custom properties for a scheme, e.g.
 *   --m3e-motion-fast-spatial-easing: linear(...);
 *   --m3e-motion-fast-spatial-duration: 417ms;
 * Usage: `transition: transform var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing);`
 */
export function schemeToCss(scheme: MotionScheme, prefix = '--m3e-motion', opts: LinearOptions = {}): string {
  return TOKEN_NAMES.map((name) => {
    const { easing, durationMs } = springToLinear(scheme[name], opts);
    return `${prefix}-${kebab(name)}-easing: ${easing};\n${prefix}-${kebab(name)}-duration: ${durationMs}ms;`;
  }).join('\n');
}

/**
 * prefers-reduced-motion: keep the *timing* but remove bounce and keep movement small.
 * Spatial springs become critically damped (zeta = 1, no overshoot); effects are untouched.
 * (M3 guidance: reduced motion should drop spatial flourish but keep fades/colour changes.)
 */
export function reducedMotionScheme(scheme: MotionScheme): MotionScheme {
  const out = { ...scheme } as Record<MotionTokenName, SpringSpec>;
  for (const n of TOKEN_NAMES) if (n.endsWith('Spatial')) out[n] = s(1, scheme[n].stiffness);
  return Object.freeze(out);
}

/**
 * Global animation-speed preference (like Mornye's MotionPace, lib/theme/app_motion.dart):
 * speed 2 = twice as fast. Scales stiffness by speed^2, which keeps zeta (the "shape") and
 * divides all times by `speed`.
 */
export function paceSpring(spec: SpringSpec, speed: number): SpringSpec {
  if (!(speed > 0) || !Number.isFinite(speed)) return spec;
  return s(spec.dampingRatio, spec.stiffness * speed * speed);
}

// ---------------------------------------------------------------------------
// 5. SpringAnimator: velocity-preserving retargeting (browser only)
// ---------------------------------------------------------------------------

/**
 * Drives a number with a spring and lets you retarget mid-flight without a velocity jump.
 * Compose does exactly this when you change an animateXAsState target.
 *
 *   const a = new SpringAnimator(EXPRESSIVE.fastSpatial, 0, (v) => el.style.setProperty('--p', String(v)));
 *   a.to(1);        // press
 *   a.to(0);        // release 80 ms later: continues from current position AND velocity
 */
export class SpringAnimator {
  private run: SpringRun | null = null;
  private t0 = 0;
  private raf = 0;
  private end = 0;
  value: number;
  velocity = 0;
  spec: SpringSpec;
  private onUpdate: (v: number) => void;
  private rest: RestOptions;
  onRest: (() => void) | undefined;
  constructor(spec: SpringSpec, initial: number, onUpdate: (v: number) => void, rest: RestOptions = {}) {
    this.spec = spec;
    this.onUpdate = onUpdate;
    this.rest = rest;
    this.value = initial;
  }
  /** True while a spring is in flight. */
  get running(): boolean {
    return this.run !== null;
  }
  /** Current position, sampled (not the last emitted frame). */
  sample(now = performance.now()): number {
    return this.run ? this.run.x((now - this.t0) / 1000) : this.value;
  }
  to(target: number, velocity?: number): void {
    // Re-asking for the target the spring already runs to (or rests at) must not restart it: a reactive caller does
    // that on every unrelated update.
    if (
      velocity === undefined &&
      this.run &&
      this.run.to === target &&
      this.run.dampingRatio === this.spec.dampingRatio &&
      this.run.omega0 === Math.sqrt(this.spec.stiffness)
    )
      return;
    if (velocity === undefined && !this.run && this.value === target) return;
    const now = performance.now();
    if (this.run) {
      const t = (now - this.t0) / 1000;
      this.value = this.run.x(t);
      this.velocity = this.run.v(t);
    }
    if (velocity !== undefined) this.velocity = velocity;
    this.run = solveSpring(this.spec, this.value, target, this.velocity);
    this.t0 = now;
    this.end = settleTime(this.run, this.rest);
    cancelAnimationFrame(this.raf);
    const tick = (ts: number) => {
      const run = this.run;
      if (!run) return;
      // `ts` is the frame's start time: it can precede `t0` (taken inside the same frame) by a few ms. Time based, never frame counted.
      const t = Math.max(0, (ts - this.t0) / 1000);
      if (t >= this.end) {
        this.value = run.to;
        this.velocity = 0;
        this.run = null;
        this.onUpdate(this.value);
        this.onRest?.();
        return;
      }
      this.value = run.x(t);
      this.velocity = run.v(t);
      this.onUpdate(this.value);
      this.raf = requestAnimationFrame(tick);
    };
    this.raf = requestAnimationFrame(tick);
  }
  /** Jump to a value without animating (reduced motion, first render). */
  snap(value: number): void {
    this.stop();
    this.value = value;
    this.velocity = 0;
    this.onUpdate(value);
  }
  /** Change the spring (e.g. speed or reduced-motion changed) without resetting position. */
  setSpec(spec: SpringSpec): void {
    this.spec = spec;
  }
  stop(): void {
    cancelAnimationFrame(this.raf);
    this.run = null;
  }
}

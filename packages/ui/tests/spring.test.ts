import { describe, expect, it, vi } from 'vitest';
import {
  EXPRESSIVE,
  evalLinearPoints,
  MOTION_SCHEMES,
  type MotionSchemeName,
  OFFICIAL_WEB_CURVES,
  paceSpring,
  reducedMotionScheme,
  STANDARD,
  schemeToCss,
  settleTime,
  solveSpring,
  springToLinear,
  TOKEN_NAMES,
} from '../src/motion/spring';

describe('spring solver', () => {
  for (const [schemeName, scheme] of Object.entries(MOTION_SCHEMES)) {
    for (const name of TOKEN_NAMES) {
      it(`${schemeName}.${name} matches a brute-force integration and has a correct derivative`, () => {
        const sp = scheme[name];
        const run = solveSpring(sp, 0, 1, 0);
        let x = 0;
        let v = 0;
        const dt = 1e-5;
        const c = 2 * sp.dampingRatio * Math.sqrt(sp.stiffness);
        let maxErr = 0;
        for (let i = 0; i < 100000; i++) {
          v += (-sp.stiffness * (x - 1) - c * v) * dt;
          x += v * dt;
          if (i % 1000 === 0) maxErr = Math.max(maxErr, Math.abs(x - run.x((i + 1) * dt)));
        }
        expect(maxErr).toBeLessThan(2e-3);
        expect(run.x(0)).toBeCloseTo(0, 12);
        expect(run.x(20)).toBeCloseTo(1, 9);
        const h = 1e-6;
        expect((run.x(0.05 + h) - run.x(0.05 - h)) / (2 * h)).toBeCloseTo(run.v(0.05), 2);
      });
    }
  }

  it('handles overdamped springs with an initial velocity', () => {
    const od = solveSpring({ dampingRatio: 1.6, stiffness: 500 }, 0, 1, 3);
    expect(od.x(0)).toBeCloseTo(0, 12);
    expect(od.v(0)).toBeCloseTo(3, 9);
    expect(od.x(10)).toBeCloseTo(1, 9);
  });

  it('rejects invalid specs', () => {
    expect(() => solveSpring({ dampingRatio: 0.5, stiffness: 0 })).toThrow(RangeError);
    expect(() => solveSpring({ dampingRatio: -1, stiffness: 10 })).toThrow(RangeError);
  });
});

describe('spring -> linear()', () => {
  for (const [schemeName, scheme] of Object.entries(MOTION_SCHEMES) as Array<
    [MotionSchemeName, typeof EXPRESSIVE]
  >) {
    for (const name of TOKEN_NAMES) {
      it(`${schemeName}.${name}: polyline error < 4e-3, exact endpoints, effects never overshoot`, () => {
        const sp = scheme[name];
        const lin = springToLinear(sp);
        const run = solveSpring(sp);
        const T = lin.durationMs / 1000;
        let maxErr = 0;
        for (let i = 0; i <= 2000; i++)
          maxErr = Math.max(maxErr, Math.abs(evalLinearPoints(lin.points, i / 2000) - run.x((i / 2000) * T)));
        expect(maxErr).toBeLessThan(0.004);
        expect(lin.points[0]![1]).toBe(0);
        expect(lin.points.at(-1)![1]).toBe(1);
        expect(lin.easing.startsWith('linear(0,')).toBe(true);
        expect(lin.easing.endsWith(', 1)')).toBe(true);
        if (name.endsWith('Effects')) expect(lin.overshoot).toBeLessThan(1e-6);
        expect(OFFICIAL_WEB_CURVES[`${schemeName}.${name}`].durationMs).toBeGreaterThan(0);
      });
    }
  }

  it('expressive fast spatial overshoots by the textbook e^(-pi z / sqrt(1 - z^2)) = 9.48 %', () => {
    const lin = springToLinear(EXPRESSIVE.fastSpatial);
    expect(lin.overshoot).toBeCloseTo(0.0948, 3);
    expect(lin.durationMs).toBeGreaterThan(300);
    expect(lin.durationMs).toBeLessThan(450);
  });

  it('feedback springs settle under 600 ms in both schemes', () => {
    for (const s of [EXPRESSIVE, STANDARD]) {
      for (const t of ['fastSpatial', 'defaultSpatial', 'fastEffects', 'defaultEffects'] as const) {
        expect(springToLinear(s[t]).durationMs).toBeLessThan(600);
      }
    }
  });

  it('reduced motion removes the overshoot, pace x2 halves the duration', () => {
    const rm = reducedMotionScheme(EXPRESSIVE);
    expect(springToLinear(rm.fastSpatial).overshoot).toBeLessThan(1e-6);
    expect(springToLinear(rm.fastEffects).durationMs).toBe(springToLinear(EXPRESSIVE.fastEffects).durationMs);
    const base = springToLinear(EXPRESSIVE.fastSpatial);
    const paced = springToLinear(paceSpring(EXPRESSIVE.fastSpatial, 2));
    expect(Math.abs((paced.durationMs * 2) / base.durationMs - 1)).toBeLessThan(0.02);
    expect(paceSpring(EXPRESSIVE.fastSpatial, 0)).toBe(EXPRESSIVE.fastSpatial);
  });

  it('settleTime shrinks with stiffness', () => {
    const slow = settleTime(solveSpring({ dampingRatio: 0.8, stiffness: 100 }));
    const fast = settleTime(solveSpring({ dampingRatio: 0.8, stiffness: 1000 }));
    expect(fast).toBeLessThan(slow);
  });

  it('emits CSS custom properties for every token', () => {
    const css = schemeToCss(EXPRESSIVE);
    for (const t of [
      'fast-spatial',
      'default-spatial',
      'slow-spatial',
      'fast-effects',
      'default-effects',
      'slow-effects',
    ]) {
      expect(css).toContain(`--m3e-motion-${t}-easing: linear(`);
      expect(css).toContain(`--m3e-motion-${t}-duration:`);
    }
  });
});

describe('settleTime cost (page changes froze for a second: 28 strength rings each scanned 10 s at 1 ms)', () => {
  /** The pre-envelope definition: scan the whole ceiling. */
  const bruteSettle = (run: ReturnType<typeof solveSpring>): number => {
    const dt = 0.001;
    let last = 0;
    for (let t = 0; t <= 10; t += dt) {
      if (Math.abs(run.x(t) - run.to) > 0.002 || Math.abs(run.v(t)) > 0.002 * run.omega0) last = t;
    }
    return last + dt;
  };

  it('the envelope shortcut gives the exact brute-force answer for every token, damping regime and velocity', () => {
    const specs = [
      ...Object.values(MOTION_SCHEMES).flatMap((s) => TOKEN_NAMES.map((n) => s[n])),
      { dampingRatio: 1, stiffness: 300 },
      { dampingRatio: 2.5, stiffness: 120 },
      { dampingRatio: 0.15, stiffness: 900 },
      { dampingRatio: 0.5, stiffness: 20 },
    ];
    for (const sp of specs) {
      for (const [from, to, vel] of [
        [0, 1, 0],
        [0.3, 0.9, 4],
        [1, 0, -7],
        [0, 100, 250],
      ] as const) {
        const run = solveSpring(sp, from, to, vel);
        expect(settleTime(run), JSON.stringify({ sp, from, to, vel })).toBeCloseTo(bruteSettle(run), 9);
      }
    }
  });

  it('stops scanning once the spring is inside its rest band for good', () => {
    const run = solveSpring(EXPRESSIVE.slowSpatial, 0, 1);
    let calls = 0;
    const counted = {
      ...run,
      x: (t: number) => {
        calls++;
        return run.x(t);
      },
    };
    settleTime(counted);
    expect(calls).toBeLessThan(1500); // the old scan evaluated 10 001 points
  });
});

describe('SpringAnimator retargeting', () => {
  it('asking again for the target it already runs to or rests at does not restart (or re-solve) the spring', async () => {
    const { SpringAnimator } = await import('../src/motion/spring');
    const raf = vi.spyOn(globalThis, 'requestAnimationFrame').mockImplementation(() => 1);
    vi.spyOn(globalThis, 'cancelAnimationFrame').mockImplementation(() => {});
    const now = vi.spyOn(performance, 'now');
    try {
      const a = new SpringAnimator(EXPRESSIVE.slowSpatial, 0, () => {});
      now.mockReturnValue(1000);
      a.to(0.5);
      const frames = raf.mock.calls.length;
      now.mockReturnValue(1100);
      a.to(0.5); // same target mid-flight
      expect(raf.mock.calls.length).toBe(frames);
      a.snap(0.5);
      a.to(0.5); // at rest on the target
      expect(raf.mock.calls.length).toBe(frames);
      a.to(0.8); // a real change still moves
      expect(raf.mock.calls.length).toBe(frames + 1);
    } finally {
      vi.restoreAllMocks();
    }
  });
});

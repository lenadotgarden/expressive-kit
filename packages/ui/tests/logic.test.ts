import { describe, expect, it } from 'vitest';
import {
  addDays,
  addMonths,
  daysInMonth,
  diffDays,
  monthGrid,
  parseIso,
  startOfWeek,
  toIso,
  weekday,
} from '../src/calendar';
import { waveAmplitude, wavePath } from '../src/components/wave';
import { burstPlan } from '../src/viz/celebrate';
import {
  DEFAULT_LADDER,
  heatLevel,
  heatmapGrid,
  nextMilestone,
  sinceShort,
  sparkPath,
} from '../src/viz/logic';
import { coverRadius, prng, sparkPattern, staggerDelays } from '../src/motion/actions';
import { computePosition } from '../src/overlay/floating';
import { rubber } from '../src/util';

describe('calendar', () => {
  it('parses and validates ISO dates', () => {
    expect(parseIso('2026-12-19')).toEqual({ y: 2026, m: 12, d: 19 });
    expect(parseIso('2026-02-30')).toBeNull();
    expect(parseIso('nope')).toBeNull();
    expect(toIso({ y: 2026, m: 1, d: 5 })).toBe('2026-01-05');
  });
  it('knows month lengths including leap years', () => {
    expect(daysInMonth(2024, 2)).toBe(29);
    expect(daysInMonth(2026, 2)).toBe(28);
    expect(daysInMonth(2026, 12)).toBe(31);
  });
  it('adds days and months across boundaries (DST-free)', () => {
    expect(toIso(addDays({ y: 2026, m: 12, d: 31 }, 1))).toBe('2027-01-01');
    expect(toIso(addDays({ y: 2026, m: 3, d: 1 }, -1))).toBe('2026-02-28');
    expect(toIso(addMonths({ y: 2026, m: 1, d: 31 }, 1))).toBe('2026-02-28');
    expect(toIso(addMonths({ y: 2026, m: 1, d: 15 }, -2))).toBe('2025-11-15');
    expect(diffDays({ y: 2026, m: 12, d: 19 }, { y: 2026, m: 1, d: 1 })).toBe(352);
  });
  it('builds month grids of full weeks', () => {
    const g = monthGrid(2026, 12, 1);
    expect(g.every((r) => r.length === 7)).toBe(true);
    expect(weekday(g[0]![0]!)).toBe(1);
    expect(g.flat().some((c) => toIso(c) === '2026-12-31')).toBe(true);
    expect(weekday(startOfWeek({ y: 2026, m: 12, d: 19 }, 1))).toBe(1);
    expect(monthGrid(2026, 2, 1).length).toBe(5);
    expect(monthGrid(2026, 2, 0).length).toBe(4);
  });
});

describe('kit logic', () => {
  it('since formatting', () => {
    expect(sinceShort(0)).toEqual({ value: '0', unit: 'd' });
    expect(sinceShort(21)).toEqual({ value: '3', unit: 'w' });
    expect(sinceShort(150)).toEqual({ value: '5', unit: 'mo' });
    expect(sinceShort(800)).toEqual({ value: '2.2', unit: 'y' });
  });
  it('milestone progress', () => {
    expect(nextMilestone(0)).toMatchObject({ previous: 0, next: 1, progress: 0 });
    const m = nextMilestone(23);
    expect(m).toMatchObject({ previous: 14, next: 30, remaining: 7 });
    expect(m.progress).toBeCloseTo(9 / 16, 5);
    expect(nextMilestone(800)).toMatchObject({ next: null, progress: 1 });
    expect(DEFAULT_LADDER[0]).toBe(1);
  });
  it('heat levels: zero only for zero, strongest step at max', () => {
    expect([0, 0.1, 1, 2, 3, 4, 9].map((v) => heatLevel(v, 4))).toEqual([0, 1, 1, 2, 3, 4, 4]);
    expect(heatLevel(5, 0)).toBe(0);
  });
  it('heatmap grid: 53 weeks x 7 days ending in the current week, future cells flagged', () => {
    const now = { y: 2026, m: 12, d: 19 };
    const cells = heatmapGrid(now, 53, 1, now);
    expect(cells).toHaveLength(53 * 7);
    expect(cells[0]!.row).toBe(0);
    expect(cells.at(-1)!.col).toBe(52);
    expect(cells.find((c) => c.iso === '2026-12-19')!.future).toBe(false);
    expect(cells.find((c) => c.iso === '2026-12-20')!.future).toBe(true);
    expect(new Set(cells.map((c) => c.iso)).size).toBe(cells.length);
  });
  it('sparkline path stays inside the box and handles tiny inputs', () => {
    const { d, points } = sparkPath([1, 5, 2, 9, 4], 100, 30, 3);
    expect(d.startsWith('M')).toBe(true);
    for (const [x, y] of points) {
      expect(x).toBeGreaterThanOrEqual(3);
      expect(x).toBeLessThanOrEqual(97);
      expect(y).toBeGreaterThanOrEqual(3);
      expect(y).toBeLessThanOrEqual(27);
    }
    expect(sparkPath([], 10, 10).d).toBe('');
    expect(sparkPath([4], 10, 10).points).toHaveLength(1);
    expect(sparkPath([2, 2, 2], 10, 10).d).not.toMatch(/NaN/);
  });
  it('burst plan is deterministic per seed', () => {
    expect(burstPlan(8, 50, 10, 3)).toEqual(burstPlan(8, 50, 10, 3));
    expect(burstPlan(8, 50, 10, 3)).not.toEqual(burstPlan(8, 50, 10, 4));
    expect(burstPlan(8, 50, 10, 3)).toHaveLength(8);
  });
});

describe('motion helpers', () => {
  it('stagger delays are capped', () => {
    expect(staggerDelays(5, 30, 3)).toEqual([0, 30, 60, 90, 90]);
    expect(staggerDelays(0)).toEqual([]);
    expect(Math.max(...staggerDelays(100, 20, 10))).toBe(200);
  });
  it('prng and sparkle pattern are deterministic and inside the circle', () => {
    expect(prng(1)()).toBe(prng(1)());
    const a = sparkPattern(9, 5);
    expect(a).toEqual(sparkPattern(9, 5));
    for (const [x, y] of a) expect(Math.hypot(x - 0.5, y - 0.5)).toBeLessThanOrEqual(0.5);
  });
  it('ripple radius reaches the farthest corner', () => {
    expect(coverRadius(0, 0, 30, 40)).toBe(50);
    expect(coverRadius(15, 20, 30, 40)).toBeCloseTo(25, 5);
  });
  it('rubber band resists and stays below the dimension', () => {
    expect(rubber(0, 100)).toBe(0);
    expect(rubber(1000, 100)).toBeLessThan(100);
    expect(rubber(200, 100)).toBeGreaterThan(rubber(100, 100));
  });
  it('wave helpers', () => {
    expect([0.05, 0.1, 0.5, 0.95, 1].map(waveAmplitude)).toEqual([0, 0, 1, 0, 0]);
    expect(wavePath(0, 0, 5, 3, 40, 0)).toBe('');
    expect(wavePath(0, 100, 5, 0, 40, 0)).toBe('M0.00 5L100.00 5');
    expect(wavePath(0, 100, 5, 3, 40, 0).split('L').length).toBeGreaterThan(20);
  });
});

describe('floating position', () => {
  const vp = { width: 400, height: 600 };
  const anchor = { left: 100, top: 100, width: 80, height: 40 };
  const box = { width: 160, height: 200 };
  it('places below and start-aligned by default', () => {
    expect(computePosition(anchor, box, 'bottom-start', vp)).toMatchObject({
      x: 100,
      y: 144,
      placement: 'bottom-start',
    });
  });
  it('end-aligns, and mirrors in RTL', () => {
    expect(computePosition(anchor, box, 'bottom-end', vp).x).toBe(20);
    expect(computePosition(anchor, box, 'bottom-start', vp, { rtl: true }).x).toBe(20);
  });
  it('flips to the top when there is no room below, and shifts into the viewport', () => {
    const low = { left: 350, top: 520, width: 40, height: 40 };
    const r = computePosition(low, box, 'bottom-start', vp);
    expect(r.placement).toBe('top-start');
    expect(r.y).toBe(520 - 200 - 4);
    expect(r.x).toBe(400 - 160 - 8);
  });
  it('keeps the box inside the viewport margin even when nothing fits', () => {
    const r = computePosition(
      { left: 0, top: 0, width: 10, height: 10 },
      { width: 500, height: 700 },
      'bottom',
      vp,
    );
    expect(r.x).toBeGreaterThanOrEqual(8);
    expect(r.y).toBeGreaterThanOrEqual(8);
  });
});

describe('floatPlan', () => {
  it('rises straight up with no target', async () => {
    const { floatPlan } = await import('../src/viz/celebrate');
    expect(floatPlan({ x: 10, y: 200 })).toEqual({ dx: 0, dy: -72 });
  });
  it('travels to the target but never less than a short hop', async () => {
    const { floatPlan } = await import('../src/viz/celebrate');
    expect(floatPlan({ x: 100, y: 400 }, { x: 40, y: 100 })).toEqual({ dx: -60, dy: -300 });
    expect(floatPlan({ x: 100, y: 120 }, { x: 100, y: 110 })).toEqual({ dx: 0, dy: -40 });
  });
});

describe('wavePath robustness', () => {
  it('returns an empty path for non finite input instead of looping', () => {
    expect(wavePath(Number.NaN, 100, 4, 3, 40, 0)).toBe('');
    expect(wavePath(0, Number.POSITIVE_INFINITY, 4, 3, 40, 0)).toBe('');
    expect(wavePath(0, 100, 4, 3, Number.NaN, 0)).toBe('');
    expect(wavePath(0, 100, 4, 3, 0, 0)).toBe('');
  });
  it('still draws a finite path ending at x1', () => {
    const d = wavePath(0, 100, 4, 3, 40, 0.25);
    expect(d.startsWith('M0.0')).toBe(true);
    expect(d).toContain('100.0');
  });
});

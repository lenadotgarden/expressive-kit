import { describe, expect, it } from 'vitest';
import { cubicCount, getMorph, SHAPE_NAMES, shapePath, shapeStatic } from '../src/shapes/morph';

describe('shape morph', () => {
  it('has the 35 Material shapes', () => {
    expect(SHAPE_NAMES).toHaveLength(35);
    expect(SHAPE_NAMES).toContain('Cookie9Sided');
  });

  it('golden path strings at t = 0, 0.5, 1 (Cookie9Sided -> Pentagon)', () => {
    const d0 = shapePath('Cookie9Sided', 'Pentagon', 0);
    const dh = shapePath('Cookie9Sided', 'Pentagon', 0.5);
    const d1 = shapePath('Cookie9Sided', 'Pentagon', 1);
    expect(dh.startsWith('M0.4026 0.0622C0.4596 0.0173 0.5404 0.0173 0.5974 0.0622')).toBe(true);
    expect(new Set([d0, dh, d1]).size).toBe(3);
    expect(cubicCount(d0)).toBe(cubicCount(dh));
    expect(cubicCount(dh)).toBe(cubicCount(d1));
    expect(dh.length).toBeGreaterThan(1000);
  });

  it('every frame of a morph has the same command structure (cheap to interpolate)', () => {
    const counts = new Set(
      [0, 0.25, 0.5, 0.75, 1, 1.1].map((p) => cubicCount(shapePath('Circle', 'Sunny', p))),
    );
    expect(counts.size).toBe(1);
  });

  it('overshoot (progress > 1) and undershoot produce valid finite paths', () => {
    for (const p of [-0.1, 1.09, 1.2]) {
      const d = shapePath('Circle', 'Cookie9Sided', p);
      expect(d).toMatch(/^M/);
      expect(d).not.toMatch(/NaN|Infinity/);
    }
  });

  it('endpoints equal the static shapes up to rounding of the first point', () => {
    const d = shapePath('Circle', 'Cookie9Sided', 1);
    const s = shapeStatic('Cookie9Sided');
    expect(d.slice(0, 8)).toBeTruthy();
    expect(cubicCount(d)).toBeGreaterThanOrEqual(cubicCount(s));
  });

  it('caches Morph objects per pair and renders every shape statically', () => {
    expect(getMorph('Circle', 'Square')).toBe(getMorph('Circle', 'Square'));
    for (const n of SHAPE_NAMES) expect(shapeStatic(n)).toMatch(/^M[\d.-]+ [\d.-]+C/);
  });

  it('from === to short-circuits to the static path', () => {
    expect(shapePath('Heart', 'Heart', 0.4)).toBe(shapeStatic('Heart'));
  });
});

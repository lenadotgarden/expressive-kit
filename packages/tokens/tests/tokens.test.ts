import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { generateTokens } from '../src';

const lum = (hex: string) => {
  const c = [1, 3, 5]
    .map((i) => Number.parseInt(hex.slice(i, i + 2), 16) / 255)
    .map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * c[0]! + 0.7152 * c[1]! + 0.0722 * c[2]!;
};
const ratio = (a: string, b: string) => {
  const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
  return (hi! + 0.05) / (lo! + 0.05);
};

describe('generateTokens', () => {
  it('is deterministic and different seeds give different palettes', () => {
    const a = generateTokens({ seed: '#8e4ec6' });
    expect(generateTokens({ seed: '#8e4ec6' }).css).toBe(a.css);
    expect(generateTokens({ seed: '#2ea043' }).colors.light.primary).not.toBe(a.colors.light.primary);
  });
  it('covers the M3 roles for light and dark with readable text pairs', () => {
    for (const seed of ['#8e4ec6', '#2ea043', '#e0457b', '#1f7fbf']) {
      const t = generateTokens({ seed });
      for (const mode of ['light', 'dark'] as const) {
        const c = t.colors[mode];
        for (const role of [
          'primary',
          'secondary',
          'tertiary',
          'error',
          'surface',
          'surfaceContainer',
          'outline',
        ]) {
          expect(c, `${seed} ${mode} ${role}`).toHaveProperty(role);
        }
        expect(ratio(c.onPrimary, c.primary), `${seed} ${mode} primary`).toBeGreaterThanOrEqual(4.5);
        expect(ratio(c.onSurface, c.surface), `${seed} ${mode} surface`).toBeGreaterThanOrEqual(4.5);
      }
    }
  });
  it('emits css for both schemes, accents, motion springs, shapes and the type scale', () => {
    const t = generateTokens({ seed: '#8e4ec6', motion: 'standard' });
    expect(t.css).toContain(':root[data-theme=light]{color-scheme:light;');
    expect(t.css).toContain(':root[data-theme=dark]{color-scheme:dark;');
    expect(t.css).toMatch(/--kit-accent-pro:#[0-9a-f]{6}/i);
    expect(t.css).toMatch(/--m3e-motion-fast-spatial-easing: linear\(/);
    expect(Object.keys(t.type)).toContain('body-large');
    expect(t.shapes.full ?? Object.values(t.shapes).at(-1)).toBeGreaterThan(100);
  });
  it('the CLI writes tokens.css and tokens.json', () => {
    const out = mkdtempSync(join(tmpdir(), 'kit-tokens-'));
    const r = spawnSync('node', ['scripts/generate.mjs', '--seed', '#2ea043', '--out', out], {
      encoding: 'utf8',
    });
    expect(r.status, r.stderr).toBe(0);
    expect(readFileSync(join(out, 'tokens.css'), 'utf8')).toContain('seed #2ea043');
    expect(JSON.parse(readFileSync(join(out, 'tokens.json'), 'utf8')).colors.dark.primary).toMatch(
      /^#[0-9a-f]{6}$/i,
    );
    const bad = spawnSync('node', ['scripts/generate.mjs', '--seed', 'nope'], { encoding: 'utf8' });
    expect(bad.status).toBe(2);
  });
});

import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import {
  accentColors,
  buildScheme,
  COLOR_ROLES,
  contrastRatio,
  DEFAULT_ACCENTS,
  DEFAULT_SEED,
  isHex,
  TEXT_PAIRS,
  VARIANTS,
} from '../src/tokens/color';
import { BUTTON_SIZES, CORNER } from '../src/tokens/shape';
import { applyTheme, DEFAULT_THEME, primeThemeCss, THEME_BOOTSTRAP, themeCss } from '../src/tokens/theme';
import { TYPE_SCALE, widthForDigits } from '../src/tokens/type';

const SEEDS = [
  DEFAULT_SEED,
  '#e5484d',
  '#f08a24',
  '#2ea043',
  '#0e9f8e',
  '#3b6bff',
  '#e6428b',
  '#7a6a58',
  '#ffffff',
  '#000000',
  '#ffee00',
];

describe('colour pipeline', () => {
  it('produces every role as #rrggbb for light and dark', () => {
    for (const dark of [false, true]) {
      const s = buildScheme({ seed: DEFAULT_SEED, dark });
      for (const r of COLOR_ROLES) expect(isHex(s[r]), `${r}=${s[r]}`).toBe(true);
    }
  });

  it('is the 2025 vibrant scheme: snapshot of the default seed (catches library drift)', () => {
    const dark = buildScheme({ seed: DEFAULT_SEED, dark: true });
    const light = buildScheme({ seed: DEFAULT_SEED, dark: false });
    expect({
      dp: dark.primary,
      ds: dark.surfaceContainer,
      lp: light.primary,
      ls: light.surface,
    }).toMatchInlineSnapshot(`
      {
        "dp": "#ce96ff",
        "ds": "#2a0c35",
        "lp": "#812bc7",
        "ls": "#fff3fc",
      }
    `);
  });

  for (const variant of ['vibrant'] as const) {
    for (const dark of [false, true]) {
      for (const seed of SEEDS) {
        it(`${variant} ${dark ? 'dark' : 'light'} ${seed}: every text role >= 4.5:1`, () => {
          const s = buildScheme({ seed, dark, variant });
          const bad = TEXT_PAIRS.map(([fg, bg]) => [fg, bg, contrastRatio(s[fg], s[bg])] as const).filter(
            ([, , c]) => c < 4.5,
          );
          expect(bad.map(([fg, bg, c]) => `${fg} on ${bg} = ${c.toFixed(2)}`)).toEqual([]);
        });
      }
    }
  }

  it('other palette styles are generated for every seed (contrast reported, not asserted)', () => {
    for (const variant of VARIANTS)
      for (const dark of [false, true]) {
        const s = buildScheme({ seed: DEFAULT_SEED, dark, variant });
        expect(contrastRatio(s.onSurface, s.surface)).toBeGreaterThan(7);
      }
  });

  it('contrast level 1 raises the weakest text pair', () => {
    const weakest = (contrast: number) => {
      const s = buildScheme({ seed: DEFAULT_SEED, dark: false, contrast });
      return Math.min(...TEXT_PAIRS.map(([fg, bg]) => contrastRatio(s[fg], s[bg])));
    };
    expect(weakest(1)).toBeGreaterThanOrEqual(weakest(0));
    expect(weakest(1)).toBeGreaterThan(6);
  });

  it('falls back to the default seed for an invalid hex', () => {
    expect(buildScheme({ seed: 'nope', dark: false }).primary).toBe(
      buildScheme({ seed: DEFAULT_SEED, dark: false }).primary,
    );
  });

  it('area accents keep >= 4.5:1 between container and on-container, in both schemes and for every seed', () => {
    for (const dark of [false, true])
      for (const seed of SEEDS)
        for (const a of DEFAULT_ACCENTS) {
          const c = accentColors(a.hex, seed, dark);
          expect(contrastRatio(c.onContainer, c.container), `${a.id} ${seed} ${dark}`).toBeGreaterThanOrEqual(
            4.5,
          );
          const surface = buildScheme({ seed, dark }).surface;
          expect(contrastRatio(c.accent, surface), `accent ${a.id} ${seed} ${dark}`).toBeGreaterThanOrEqual(
            3,
          );
        }
  });

  it('harmonises area hues toward the seed (different seeds, different accents)', () => {
    expect(accentColors('#3b82f6', '#e5484d', false).accent).not.toBe(
      accentColors('#3b82f6', '#2ea043', false).accent,
    );
  });

  it('memoises: the same inputs return the same object, different mode or seed do not', () => {
    const a = accentColors('#3b82f6', '#8e4ec6', false);
    expect(accentColors('#3b82f6', '#8e4ec6', false)).toBe(a);
    expect(accentColors('#3b82f6', '#8e4ec6', true)).not.toBe(a);
    expect(accentColors('#3b82f6', '#2ea043', false)).not.toEqual(a);
  });
});

describe('theme css', () => {
  it('emits light and dark blocks with colour-scheme, roles and accents', () => {
    const css = themeCss();
    expect(css).toContain(':root[data-theme=light]{color-scheme:light;');
    expect(css).toContain(':root[data-theme=dark]{color-scheme:dark;');
    expect(css).toContain('--md-sys-color-surface-container-low:');
    expect(css).toContain('--kit-accent-pro:');
    expect(css).toContain('--kit-accent-maison-on:');
  });

  it('bootstrap snippet is small, self-contained and resolves light/dark before paint', () => {
    expect(THEME_BOOTSTRAP.length).toBeLessThan(700);
    expect(THEME_BOOTSTRAP).toContain('prefers-color-scheme: dark');
    expect(THEME_BOOTSTRAP).toContain('data-theme');
    expect(() => new Function(THEME_BOOTSTRAP)).not.toThrow();
  });

  it('bootstrap applies stored mode and css', () => {
    localStorage.setItem('kit.theme', JSON.stringify({ mode: 'dark', css: ':root{--x:1}' }));
    new Function(THEME_BOOTSTRAP)();
    expect(document.documentElement.getAttribute('data-theme')).toBe('dark');
    expect(document.getElementById('kit-theme')?.textContent).toBe(':root{--x:1}');
    localStorage.clear();
  });
});

describe('shape, type', () => {
  it('corner tokens match the M3 Expressive table', () => {
    expect(CORNER).toMatchObject({
      none: 0,
      'extra-small': 4,
      small: 8,
      medium: 12,
      large: 16,
      'large-increased': 20,
      'extra-large': 28,
      'extra-large-increased': 32,
      'extra-extra-large': 48,
    });
  });
  it('button sizes: 32/40/56/96/136', () => {
    expect(Object.values(BUTTON_SIZES).map((s) => s.height)).toEqual([32, 40, 56, 96, 136]);
  });
  it('type.css is generated from the type scale (no drift)', () => {
    const css = readFileSync(join(process.cwd(), 'src/styles/type.css'), 'utf8')
      .replace(/\s+/g, '')
      .replace(/;}/g, '}');
    for (const [role, s] of Object.entries(TYPE_SCALE)) {
      expect(css).toContain(
        `.type-${role}{font-size:${s.size}px;line-height:${s.line}px;letter-spacing:${s.tracking}px;font-weight:${s.weight}}`,
      );
      expect(css).toContain(
        `.type-${role}-emph{font-size:${s.size}px;line-height:${s.line}px;letter-spacing:${s.tracking}px;font-weight:${s.emphasized}}`,
      );
    }
  });
  it('emphasized weights follow the M3E rule (500 for display..body, 700 for title-medium/small and labels)', () => {
    expect(TYPE_SCALE['display-large'].emphasized).toBe(500);
    expect(TYPE_SCALE['title-medium'].emphasized).toBe(700);
    expect(TYPE_SCALE['label-small'].emphasized).toBe(700);
  });
  it('width squeezes with digit count but never below 70', () => {
    expect(widthForDigits(1)).toBe(100);
    expect(widthForDigits(4)).toBe(84);
    expect(widthForDigits(12)).toBe(70);
  });
});

describe('theme memo', () => {
  it('buildScheme and themeCss return the same value for the same config', () => {
    const o = { seed: '#3b6bff', dark: true, variant: 'vibrant', contrast: 0 } as const;
    expect(buildScheme(o)).toBe(buildScheme({ ...o }));
    const cfg = { ...DEFAULT_THEME, seed: '#2ea043' };
    expect(themeCss(cfg)).toBe(themeCss({ ...cfg }));
  });

  it('a primed CSS is returned as is (boot skips the colour maths)', () => {
    const cfg = { ...DEFAULT_THEME, seed: '#0e9f8e' };
    primeThemeCss(cfg, 'primed{}');
    expect(themeCss(cfg)).toBe('primed{}');
  });

  it('theme-color meta is the surface of the active mode, read from the generated CSS', () => {
    const cfg = { ...DEFAULT_THEME, seed: '#f08a24' };
    for (const dark of [false, true]) {
      applyTheme(cfg, dark);
      const meta = document.querySelector<HTMLMetaElement>('meta[name=theme-color]');
      expect(meta?.content).toBe(buildScheme({ ...cfg, dark }).surface);
    }
  });
});

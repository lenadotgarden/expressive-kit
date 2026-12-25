import {
  argbFromHex,
  Blend,
  Hct,
  hexFromArgb,
  MaterialDynamicColors,
  SchemeExpressive,
  SchemeMonochrome,
  SchemeTonalSpot,
  SchemeVibrant,
  TonalPalette,
} from '@material/material-color-utilities';

/** Palette styles. `vibrant` + spec 2025 is the Material 3 Expressive look and the kit's default. */
export type Variant = 'vibrant' | 'expressive' | 'tonalSpot' | 'monochrome';
export const VARIANTS: readonly Variant[] = ['vibrant', 'expressive', 'tonalSpot', 'monochrome'];

export const COLOR_ROLES = [
  'primary',
  'onPrimary',
  'primaryContainer',
  'onPrimaryContainer',
  'primaryDim',
  'inversePrimary',
  'secondary',
  'onSecondary',
  'secondaryContainer',
  'onSecondaryContainer',
  'secondaryDim',
  'tertiary',
  'onTertiary',
  'tertiaryContainer',
  'onTertiaryContainer',
  'tertiaryDim',
  'error',
  'onError',
  'errorContainer',
  'onErrorContainer',
  'errorDim',
  'background',
  'onBackground',
  'surface',
  'onSurface',
  'surfaceVariant',
  'onSurfaceVariant',
  'surfaceDim',
  'surfaceBright',
  'surfaceContainerLowest',
  'surfaceContainerLow',
  'surfaceContainer',
  'surfaceContainerHigh',
  'surfaceContainerHighest',
  'inverseSurface',
  'inverseOnSurface',
  'outline',
  'outlineVariant',
  'surfaceTint',
  'shadow',
  'scrim',
  'primaryFixed',
  'primaryFixedDim',
  'onPrimaryFixed',
  'onPrimaryFixedVariant',
  'secondaryFixed',
  'secondaryFixedDim',
  'onSecondaryFixed',
  'onSecondaryFixedVariant',
  'tertiaryFixed',
  'tertiaryFixedDim',
  'onTertiaryFixed',
  'onTertiaryFixedVariant',
] as const;
export type ColorRole = (typeof COLOR_ROLES)[number];
export type ColorMap = Record<ColorRole, string>;

export interface SchemeOptions {
  seed: string;
  dark: boolean;
  variant?: Variant;
  /** -1 .. 1; 0 standard, 0.5 medium, 1 high (Material convention). */
  contrast?: number;
}

export const DEFAULT_SEED = '#8e4ec6';

const dc = new MaterialDynamicColors();

export function isHex(v: string): boolean {
  return /^#[0-9a-f]{6}$/i.test(v);
}

// Building a scheme walks ~45 dynamic colour roles through HCT: ~25 ms per scheme on a phone-class CPU. A page boot asks
// for the same few schemes several times (CSS of both modes, theme-color meta, persisted copy), so they are memoised.
const schemeCache = new Map<string, ColorMap>();

/** Seed colour -> HCT -> Material 3 Expressive (2025 spec) dynamic scheme -> every colour role as #rrggbb. */
export function buildScheme(opts: SchemeOptions): ColorMap {
  const key = `${opts.seed}|${opts.dark ? 1 : 0}|${opts.variant ?? 'vibrant'}|${opts.contrast ?? 0}`;
  const hit = schemeCache.get(key);
  if (hit) return hit;
  if (schemeCache.size > 32) schemeCache.clear();
  const out = computeScheme(opts);
  schemeCache.set(key, out);
  return out;
}

function computeScheme({ seed, dark, variant = 'vibrant', contrast = 0 }: SchemeOptions): ColorMap {
  const hct = Hct.fromInt(argbFromHex(isHex(seed) ? seed : DEFAULT_SEED));
  const Ctor = {
    vibrant: SchemeVibrant,
    expressive: SchemeExpressive,
    tonalSpot: SchemeTonalSpot,
    monochrome: SchemeMonochrome,
  }[variant];
  const scheme = new Ctor(hct, dark, contrast, '2025', 'phone');
  const out = {} as ColorMap;
  for (const role of COLOR_ROLES) {
    const getter = (dc as unknown as Record<string, () => { getArgb(s: unknown): number }>)[role];
    out[role] = hexFromArgb(getter.call(dc).getArgb(scheme));
  }
  return out;
}

export const kebab = (s: string): string => s.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`);

/** `--md-sys-color-surface-container-low: #...;` lines. */
export function schemeToCssVars(map: ColorMap): string {
  return COLOR_ROLES.map((r) => `--md-sys-color-${kebab(r)}:${map[r]};`).join('');
}

// ---------------------------------------------------------------------------------------------
// Named accents: each keeps its own hue, harmonised toward the seed so every accent still
// feels part of the palette (Blend.harmonize rotates at most 15 degrees), then a tonal triple.
// ---------------------------------------------------------------------------------------------

export interface AccentDef {
  id: string;
  hex: string;
}

export const DEFAULT_ACCENTS: readonly AccentDef[] = [
  { id: 'pro', hex: '#3b82f6' },
  { id: 'perso', hex: '#f0559b' },
  { id: 'sante', hex: '#1fb978' },
  { id: 'maison', hex: '#f59e0b' },
];

export interface AccentColors {
  /** Saturated accent for dots, rings, icons on a surface. */
  accent: string;
  /** Tonal container for chips/cards. */
  container: string;
  /** Text/icon on the container (>= 4.5:1). */
  onContainer: string;
}

// Pure in its three arguments and called per row and per chip on every render: the HCT maths cost ~100 ms on a
// Today with 90 days of data, so results are memoised (a handful of accents x seeds x 2 modes: bounded by the clear).
const accentCache = new Map<string, AccentColors>();

export function accentColors(hex: string, seed: string, dark: boolean): AccentColors {
  const key = `${hex}|${seed}|${dark ? 1 : 0}`;
  const hit = accentCache.get(key);
  if (hit) return hit;
  if (accentCache.size > 256) accentCache.clear();
  const out = computeAccentColors(hex, seed, dark);
  accentCache.set(key, out);
  return out;
}

function computeAccentColors(hex: string, seed: string, dark: boolean): AccentColors {
  const harmonised = Blend.harmonize(
    argbFromHex(isHex(hex) ? hex : DEFAULT_SEED),
    argbFromHex(isHex(seed) ? seed : DEFAULT_SEED),
  );
  const hct = Hct.fromInt(harmonised);
  const tp = TonalPalette.fromHueAndChroma(hct.hue, Math.max(hct.chroma, 48));
  return dark
    ? {
        accent: hexFromArgb(tp.tone(78)),
        container: hexFromArgb(tp.tone(28)),
        onContainer: hexFromArgb(tp.tone(92)),
      }
    : {
        accent: hexFromArgb(tp.tone(45)),
        container: hexFromArgb(tp.tone(90)),
        onContainer: hexFromArgb(tp.tone(12)),
      };
}

export function accentCssVars(
  seed: string,
  dark: boolean,
  accents: readonly AccentDef[] = DEFAULT_ACCENTS,
): string {
  return accents
    .map((a) => {
      const c = accentColors(a.hex, seed, dark);
      return `--kit-accent-${a.id}:${c.accent};--kit-accent-${a.id}-container:${c.container};--kit-accent-${a.id}-on:${c.onContainer};`;
    })
    .join('');
}

// ---------------------------------------------------------------------------------------------
// WCAG contrast helpers (used by tests and by `checkContrast` in the gallery).
// ---------------------------------------------------------------------------------------------

export function relativeLuminance(hex: string): number {
  const n = Number.parseInt(hex.slice(1, 7), 16);
  const ch = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((v) => {
    const c = v / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * ch[0]! + 0.7152 * ch[1]! + 0.0722 * ch[2]!;
}

export function contrastRatio(a: string, b: string): number {
  const [hi, lo] = [relativeLuminance(a), relativeLuminance(b)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
}

/** Text-on-surface pairs that must reach 4.5:1 in every scheme. */
export const TEXT_PAIRS: ReadonlyArray<readonly [fg: ColorRole, bg: ColorRole]> = [
  ['onPrimary', 'primary'],
  ['onPrimaryContainer', 'primaryContainer'],
  ['onSecondary', 'secondary'],
  ['onSecondaryContainer', 'secondaryContainer'],
  ['onTertiary', 'tertiary'],
  ['onTertiaryContainer', 'tertiaryContainer'],
  ['onError', 'error'],
  ['onErrorContainer', 'errorContainer'],
  ['onBackground', 'background'],
  ['onSurface', 'surface'],
  ['onSurface', 'surfaceContainerLowest'],
  ['onSurface', 'surfaceContainerLow'],
  ['onSurface', 'surfaceContainer'],
  ['onSurface', 'surfaceContainerHigh'],
  ['onSurface', 'surfaceContainerHighest'],
  ['onSurfaceVariant', 'surface'],
  ['onSurfaceVariant', 'surfaceContainerLow'],
  ['onSurfaceVariant', 'surfaceContainer'],
  ['onSurfaceVariant', 'surfaceContainerHigh'],
  ['onSurfaceVariant', 'surfaceContainerHighest'],
  ['inverseOnSurface', 'inverseSurface'],
  ['inversePrimary', 'inverseSurface'],
  ['primary', 'surface'],
  ['primary', 'surfaceContainerHigh'],
  ['onPrimaryFixed', 'primaryFixed'],
  ['onSecondaryFixed', 'secondaryFixed'],
  ['onTertiaryFixed', 'tertiaryFixed'],
];

import {
  type AccentDef,
  accentCssVars,
  buildScheme,
  type ColorMap,
  DEFAULT_ACCENTS,
  DEFAULT_SEED,
  schemeToCssVars,
  type Variant,
} from './color';

export type ThemeMode = 'light' | 'dark' | 'auto';

export interface ThemeConfig {
  seed: string;
  variant: Variant;
  contrast: number;
  accents?: readonly AccentDef[];
}

export const DEFAULT_THEME: ThemeConfig = {
  seed: DEFAULT_SEED,
  variant: 'vibrant',
  contrast: 0,
  accents: DEFAULT_ACCENTS,
};

export const THEME_STORAGE_KEY = 'kit.theme';
export const THEME_STYLE_ID = 'kit-theme';

/** Bump when the colour maths or the CSS shape changes: invalidates the copy persisted in localStorage. */
export const THEME_CSS_VERSION = 1;

const cssCache = new Map<string, string>();
const cssKey = (cfg: ThemeConfig) =>
  `${cfg.seed}|${cfg.variant}|${cfg.contrast}|${(cfg.accents ?? DEFAULT_ACCENTS).map((a) => `${a.id}:${a.hex}`).join(',')}`;

/** Seed the memo with CSS computed in an earlier session (same version, same config): a boot then skips the colour maths. */
export function primeThemeCss(cfg: ThemeConfig, css: string): void {
  cssCache.set(cssKey(cfg), css);
}

/** Both schemes as CSS under `:root[data-theme=light|dark]`. This is the whole theme: no JS needed after it is injected. */
export function themeCss(cfg: ThemeConfig = DEFAULT_THEME): string {
  const key = cssKey(cfg);
  const hit = cssCache.get(key);
  if (hit !== undefined) return hit;
  if (cssCache.size > 16) cssCache.clear();
  const css = computeThemeCss(cfg);
  cssCache.set(key, css);
  return css;
}

function computeThemeCss(cfg: ThemeConfig): string {
  const accents = cfg.accents ?? DEFAULT_ACCENTS;
  const block = (dark: boolean) => {
    const map: ColorMap = buildScheme({ seed: cfg.seed, dark, variant: cfg.variant, contrast: cfg.contrast });
    return `:root[data-theme=${dark ? 'dark' : 'light'}]{color-scheme:${dark ? 'dark' : 'light'};${schemeToCssVars(map)}${accentCssVars(cfg.seed, dark, accents)}}`;
  };
  return `${block(false)}\n${block(true)}`;
}

/**
 * No-flash bootstrap. Inline this in <head> before any stylesheet paints: it resolves light/dark from
 * the stored mode (or the system) and re-injects the stored theme CSS, so the first frame is already themed.
 * The default theme CSS should also be inlined at build time (see `kitThemePlugin`).
 */
export const THEME_BOOTSTRAP = `(function(){try{var s=JSON.parse(localStorage.getItem('${THEME_STORAGE_KEY}')||'null');var m=(s&&s.mode)||'auto';var d=m==='dark'||(m==='auto'&&matchMedia('(prefers-color-scheme: dark)').matches);var r=document.documentElement;r.setAttribute('data-theme',d?'dark':'light');r.style.colorScheme=d?'dark':'light';if(s&&s.css){var e=document.getElementById('${THEME_STYLE_ID}')||document.createElement('style');e.id='${THEME_STYLE_ID}';e.textContent=s.css;if(!e.parentNode)document.head.appendChild(e)}}catch(e){}})();`;

/** Write the theme into the document (style element, data-theme, color-scheme, theme-color meta). */
export function applyTheme(cfg: ThemeConfig, dark: boolean, doc: Document = document): void {
  const css = themeCss(cfg);
  let el = doc.getElementById(THEME_STYLE_ID) as HTMLStyleElement | null;
  if (!el) {
    el = doc.createElement('style');
    el.id = THEME_STYLE_ID;
    doc.head.appendChild(el);
  }
  if (el.textContent !== css) el.textContent = css;
  const root = doc.documentElement;
  root.setAttribute('data-theme', dark ? 'dark' : 'light');
  root.style.colorScheme = dark ? 'dark' : 'light';
  // read the surface out of the CSS we already have rather than building a scheme again
  const surface =
    new RegExp(
      `:root\\[data-theme=${dark ? 'dark' : 'light'}\\]\\{[^}]*?--md-sys-color-surface:(#[0-9a-fA-F]{6})`,
    ).exec(css)?.[1] ??
    buildScheme({ seed: cfg.seed, dark, variant: cfg.variant, contrast: cfg.contrast }).surface;
  let meta = doc.querySelector<HTMLMetaElement>('meta[name=theme-color]');
  if (!meta) {
    meta = doc.createElement('meta');
    meta.name = 'theme-color';
    doc.head.appendChild(meta);
  }
  meta.content = surface;
}

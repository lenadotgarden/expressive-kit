import { viewTransition } from '../motion/view-transition';
import { type AccentDef, DEFAULT_ACCENTS, DEFAULT_SEED, type Variant } from './color';
import {
  applyTheme,
  primeThemeCss,
  THEME_CSS_VERSION,
  THEME_STORAGE_KEY,
  THEME_STYLE_ID,
  type ThemeMode,
  themeCss,
} from './theme';

class ThemeState {
  seed = $state(DEFAULT_SEED);
  variant = $state<Variant>('vibrant');
  contrast = $state(0);
  mode = $state<ThemeMode>('auto');
  accents = $state<readonly AccentDef[]>(DEFAULT_ACCENTS);
  systemDark = $state(false);
  dark = $derived(this.mode === 'dark' || (this.mode === 'auto' && this.systemDark));
}

/** Reactive theme: change `theme.seed` and the whole app re-themes. */
export const theme = new ThemeState();

/** Change several theme fields at once inside a View Transition (cross-fade) when available. */
export function rethemeAnimated(
  patch: Partial<Pick<ThemeState, 'seed' | 'variant' | 'contrast' | 'mode'>>,
): Promise<void> {
  return viewTransition(() => {
    Object.assign(theme, patch);
    // The effect below runs on a microtask; flush it synchronously for the transition snapshot.
    applyTheme(
      { seed: theme.seed, variant: theme.variant, contrast: theme.contrast, accents: theme.accents },
      theme.dark,
    );
  });
}

let started = false;

/** Start applying the theme to the document and persisting it. Idempotent. Returns a disposer. */
export function initTheme(): () => void {
  if (typeof document === 'undefined' || started) return () => {};
  started = true;
  try {
    const saved = JSON.parse(localStorage.getItem(THEME_STORAGE_KEY) ?? 'null');
    if (saved) {
      if (typeof saved.seed === 'string') theme.seed = saved.seed;
      if (saved.variant) theme.variant = saved.variant;
      if (typeof saved.contrast === 'number') theme.contrast = saved.contrast;
      if (saved.mode === 'light' || saved.mode === 'dark' || saved.mode === 'auto') theme.mode = saved.mode;
      // the CSS we persisted last time is the answer for the same config: no colour maths on this boot
      if (saved.v === THEME_CSS_VERSION && typeof saved.css === 'string') {
        primeThemeCss(
          { seed: theme.seed, variant: theme.variant, contrast: theme.contrast, accents: theme.accents },
          saved.css,
        );
      }
    }
  } catch {
    /* ignore */
  }
  const mq = matchMedia('(prefers-color-scheme: dark)');
  theme.systemDark = mq.matches;
  const onMq = () => {
    theme.systemDark = mq.matches;
  };
  mq.addEventListener('change', onMq);
  const stop = $effect.root(() => {
    $effect(() => {
      const cfg = {
        seed: theme.seed,
        variant: theme.variant,
        contrast: theme.contrast,
        accents: theme.accents,
      };
      applyTheme(cfg, theme.dark);
      try {
        localStorage.setItem(
          THEME_STORAGE_KEY,
          JSON.stringify({
            ...cfg,
            accents: undefined,
            mode: theme.mode,
            css: themeCss(cfg),
            id: THEME_STYLE_ID,
            v: THEME_CSS_VERSION,
          }),
        );
      } catch {
        /* storage unavailable */
      }
    });
  });
  return () => {
    stop();
    mq.removeEventListener('change', onMq);
    started = false;
  };
}

/** Runtime feature probes (Safari / WKWebView / WebKitGTK safe: every one is feature-detected, never assumed). */
const css = (prop: string, value: string): boolean =>
  typeof CSS !== 'undefined' && typeof CSS.supports === 'function' && CSS.supports(prop, value);

export interface Support {
  linearEasing: boolean;
  cornerShape: boolean;
  anchorPositioning: boolean;
  viewTransitions: boolean;
  interpolateSize: boolean;
  popover: boolean;
  scrollTimeline: boolean;
  vibrate: boolean;
}

export function detectSupport(): Support {
  const hasDoc = typeof document !== 'undefined';
  return {
    linearEasing: css('transition-timing-function', 'linear(0, 1)'),
    cornerShape: css('corner-shape', 'squircle'),
    anchorPositioning: css('anchor-name', '--a') && css('position-area', 'top'),
    viewTransitions: hasDoc && 'startViewTransition' in document,
    interpolateSize: css('interpolate-size', 'allow-keywords'),
    popover: typeof HTMLElement !== 'undefined' && 'popover' in HTMLElement.prototype,
    scrollTimeline: css('animation-timeline', 'scroll()'),
    vibrate: typeof navigator !== 'undefined' && 'vibrate' in navigator,
  };
}

let cached: Support | undefined;
/** Lazily computed, cached probe result. */
export const support = (): Support => {
  cached ??= detectSupport();
  return cached;
};

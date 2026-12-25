// Edge swipe back for the native shell. The system gesture of WKWebView (`allowsBackForwardNavigationGestures`) swipes
// between two *documents*; this app is one document with pushState entries, so the system had no snapshot of the page
// underneath and showed an empty one. The shell turns that gesture off and this module does the swipe itself: the
// page follows the finger, a shadow marks its edge, and on release it either slides off (then the router goes back
// without its own transition) or springs back. Only on pages that have a parent (level !== 'top').
import { router, swipeBack } from './router.svelte';

const EDGE = 24; // px from the left edge where a swipe may start
const COMMIT = 0.34; // fraction of the width that commits the swipe
const FLING = 0.45; // px/ms that commits it whatever the distance

export interface SwipeEnv {
  /** Reduced motion: no slide, the router just goes back. */
  reduced: () => boolean;
}

/** Pure decision, tested: does a release at `dx` px (of `width`) with horizontal velocity `v` px/ms commit? */
export function commits(dx: number, width: number, v: number): boolean {
  return dx > 0 && (dx / width > COMMIT || v > FLING);
}

/** Can this touch start a swipe back? (a parent page exists, no sheet or dialog is open, it starts at the edge) */
export function canStart(x: number): boolean {
  if (x > EDGE) return false;
  if (router.match.route.level === 'top') return false;
  if (document.querySelector('dialog[open], [data-overlay-open]')) return false;
  return true;
}

export function startSwipeBack(
  env: SwipeEnv = { reduced: () => matchMedia('(prefers-reduced-motion: reduce)').matches },
): () => void {
  let t0: { x: number; y: number; id: number } | null = null;
  let locked = false;
  let col: HTMLElement | null = null;
  let samples: Array<[number, number]> = [];
  let busy = false;

  const reset = () => {
    t0 = null;
    locked = false;
    samples = [];
  };
  const style = (dx: number, w: number) => {
    if (!col) return;
    col.style.transform = `translateX(${dx}px)`;
    const p = Math.min(1, dx / w);
    col.style.boxShadow = `-12px 0 32px rgba(0,0,0,${0.22 * (1 - p * 0.6)})`;
  };
  const clear = () => {
    if (!col) return;
    col.style.transform = '';
    col.style.boxShadow = '';
    col.style.willChange = '';
    document.documentElement.classList.remove('swiping');
  };

  const onStart = (e: TouchEvent) => {
    if (busy || e.touches.length !== 1) return;
    const t = e.touches[0]!;
    if (!canStart(t.clientX)) return;
    t0 = { x: t.clientX, y: t.clientY, id: t.identifier };
    samples = [[performance.now(), 0]];
  };
  const onMove = (e: TouchEvent) => {
    if (!t0) return;
    const t = [...e.touches].find((x) => x.identifier === t0!.id);
    if (!t) return;
    const dx = t.clientX - t0.x;
    const dy = t.clientY - t0.y;
    if (!locked) {
      if (Math.abs(dy) > 10 && Math.abs(dy) > Math.abs(dx)) return reset(); // a vertical scroll
      if (dx < 8) return;
      locked = true;
      col = document.querySelector<HTMLElement>('.app .col');
      if (!col) return reset();
      col.style.willChange = 'transform';
      document.documentElement.classList.add('swiping');
    }
    e.preventDefault();
    const w = innerWidth;
    const x = Math.max(0, dx);
    style(x, w);
    const now = performance.now();
    samples.push([now, x]);
    samples = samples.filter(([s]) => now - s < 100);
  };
  const onEnd = async () => {
    if (!t0 || !locked || !col) return reset();
    const el = col;
    const w = innerWidth;
    const a = samples[0];
    const b = samples[samples.length - 1];
    const dx = b?.[1] ?? 0;
    const v = a && b && b[0] > a[0] ? (b[1] - a[1]) / (b[0] - a[0]) : 0;
    reset();
    busy = true;
    try {
      if (commits(dx, w, v)) {
        if (!env.reduced()) {
          const rest = Math.max(120, Math.min(260, ((w - dx) / Math.max(0.8, v)) | 0));
          await el.animate([{ transform: `translateX(${dx}px)` }, { transform: `translateX(${w}px)` }], {
            duration: rest,
            easing: 'cubic-bezier(0.2, 0.8, 0.2, 1)',
            fill: 'forwards',
          }).finished;
        }
        await swipeBack();
        // Hold the old page off screen until the router swapped the screen, then reveal the new one sliding in.
        for (const an of el.getAnimations()) an.cancel();
        clear();
        if (!env.reduced()) {
          const main = document.querySelector<HTMLElement>('.app .col main');
          main?.animate(
            [
              { transform: 'translateX(-28%)', opacity: 0.55 },
              { transform: 'translateX(0)', opacity: 1 },
            ],
            { duration: 280, easing: 'cubic-bezier(0.2, 0.9, 0.25, 1)' },
          );
        }
      } else {
        if (!env.reduced()) {
          await el.animate([{ transform: `translateX(${dx}px)` }, { transform: 'translateX(0)' }], {
            duration: 220,
            easing: 'cubic-bezier(0.2, 0.8, 0.2, 1)',
          }).finished;
        }
        clear();
      }
    } finally {
      busy = false;
    }
  };
  const onCancel = () => {
    if (locked && col && !busy) clear();
    reset();
  };

  addEventListener('touchstart', onStart, { passive: true });
  addEventListener('touchmove', onMove, { passive: false });
  addEventListener('touchend', onEnd, { passive: true });
  addEventListener('touchcancel', onCancel, { passive: true });
  return () => {
    removeEventListener('touchstart', onStart);
    removeEventListener('touchmove', onMove);
    removeEventListener('touchend', onEnd);
    removeEventListener('touchcancel', onCancel);
  };
}

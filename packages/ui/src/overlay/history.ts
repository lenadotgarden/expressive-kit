/**
 * One browser history entry per open overlay (sheet, dialog, menu, palette, wizard step), so the system back button,
 * the Android/iOS back gesture and the keyboard close the overlay instead of leaving the page underneath.
 *
 * - Opening pushes an entry with the same URL and `history.state.ov = <depth>` (the router's `idx` is kept, so the
 *   router can tell "same page, overlay moved" from "another page").
 * - A `popstate` whose `ov` is lower than the number of open overlays closes the extra ones (top first).
 * - Closing from the UI (close button, Escape, backdrop, a choice) walks the entries back with one `history.go`.
 *   `settleOverlays()` lets the router wait for that before it pushes a page, otherwise the pending traversal
 *   would pop the page that was just pushed.
 */

interface Entry {
  close: () => void;
  /** False once closed from the UI while entries above it were still open (the entry stays as a ghost). */
  live: boolean;
}

const stack: Entry[] = [];
/** Entries to walk back, collected within one tick so several closes become a single `history.go`. */
let owed = 0;
let scheduled = false;
/** Traversals started by us and not yet seen as `popstate`. */
let pending = 0;
let waiters: Array<() => void> = [];
let listening = false;

const depthOf = (st: unknown): number => {
  const v = (st as { ov?: unknown } | null)?.ov;
  return typeof v === 'number' && v > 0 ? v : 0;
};

const busy = () => pending > 0 || owed > 0;

function flush(): void {
  if (busy()) return;
  const w = waiters;
  waiters = [];
  for (const f of w) f();
}

function walkBack(): void {
  scheduled = false;
  const n = owed;
  owed = 0;
  if (n > 0) {
    pending++;
    history.go(-n);
  } else flush();
}

function owe(n: number): void {
  owed += n;
  if (!scheduled) {
    scheduled = true;
    queueMicrotask(walkBack);
  }
}

function safeClose(e: Entry): void {
  if (!e.live) return;
  e.live = false;
  try {
    e.close();
  } catch (err) {
    console.error('[kit] overlay close failed', err);
  }
}

function onPop(e: PopStateEvent): void {
  if (pending > 0) pending--;
  const ov = depthOf(e.state);
  while (stack.length > ov) safeClose(stack.pop()!);
  if (ov > stack.length && !busy()) {
    // Forward onto an overlay entry that is not open, or a reload: step back to the page itself.
    pending++;
    history.go(-(ov - stack.length));
    return;
  }
  flush();
}

function listen(): void {
  if (listening || typeof window === 'undefined') return;
  listening = true;
  addEventListener('popstate', onPop);
}

/**
 * Register an open overlay. `close` must close it without touching history (set the `open` flag). Returns the
 * release function to call when the overlay is closed from the UI (idempotent; a no-op once `popstate` closed it).
 */
export function openOverlay(close: () => void): () => void {
  listen();
  const entry: Entry = { close, live: true };
  let cancelled = false;
  const push = () => {
    if (cancelled) return;
    stack.push(entry);
    try {
      history.pushState({ ...(history.state as object | null), ov: stack.length }, '');
    } catch {
      /* history is unavailable (sandboxed frame): the overlay simply has no back entry */
    }
  };
  // a traversal still in flight would pop the entry we are about to push: wait for it
  if (busy()) waiters.push(push);
  else push();
  return () => {
    cancelled = true;
    if (!stack.includes(entry)) return;
    entry.live = false;
    let n = 0;
    while (stack.length && !stack[stack.length - 1]!.live) {
      stack.pop();
      n++;
    }
    if (n > 0) owe(n);
  };
}

/** Number of overlays that are open right now. */
export function overlayDepth(): number {
  return stack.filter((e) => e.live).length;
}

/**
 * Close every open overlay (a navigation is about to happen) and resolve once the history is back on the page's
 * own entry. Resolves immediately when nothing is open or in flight.
 */
export function settleOverlays(): Promise<void> {
  for (const e of [...stack].reverse()) safeClose(e);
  const n = stack.length;
  stack.length = 0;
  if (n > 0) owed += n;
  if (owed > 0) walkBack();
  if (!busy()) return Promise.resolve();
  return new Promise((resolve) => {
    // a lost popstate must never freeze navigation
    const t = setTimeout(() => {
      pending = 0;
      flush();
    }, 400);
    waiters.push(() => {
      clearTimeout(t);
      resolve();
    });
  });
}

/** Test hook: forget everything (a new page load starts clean anyway). */
export function resetOverlaysForTest(): void {
  stack.length = 0;
  pending = 0;
  owed = 0;
  scheduled = false;
  waiters = [];
}

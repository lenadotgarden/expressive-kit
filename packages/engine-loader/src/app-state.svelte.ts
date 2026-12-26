// The `live` / `act` store pattern: ONE reactive revision counter drives every screen.
//
//   const app = createAppState<MyCommands>();
//   export const { live, act } = bindApp(app, { onError, undoLabel, ... });
//
// The module is parametrised by the app (its command map) and has no knowledge of the domain. Svelte 5 runes only.
import { Engine, EngineError, type SyncClient, type SyncStatus } from './index';
import type { AnyCommands, CommandMap, CommandName, Input, OpWire, Output } from './types';

/** The one global application state: engine, sync status and the revision counter that drives reactivity. */
export class AppState<C extends CommandMap = AnyCommands> {
  engine = $state.raw<Engine<C> | null>(null);
  /** Bumps whenever the folded state may have changed (local write, remote op, import, day rollover). */
  revision = $state(0);
  /** Current civil day as seen by the engine. */
  today = $state('');
  ready = $state(false);
  /** `performance.now()` when the engine became ready (cold start measurement). */
  readyAt = 0;
  bootError = $state<string | null>(null);
  sync = $state.raw<SyncClient | null>(null);
  syncStatus = $state<SyncStatus>({
    state: 'disabled',
    pending: 0,
    lastSyncAt: null,
    live: 'off',
    cursor: 0,
  });
  online = $state(typeof navigator === 'undefined' ? true : navigator.onLine);
  storageKind = $state<'idb' | 'memory'>('idb');
}

/** Create the state holder. One per app. */
export function createAppState<C extends CommandMap = AnyCommands>(): AppState<C> {
  return new AppState<C>();
}

/**
 * Structural sharing: `next` with every subtree that equals the same place in `prev` replaced by the `prev`
 * reference. A recomputed query result then keeps the identity of everything that did not change, so a list
 * of 28 rows re-renders (and re-runs its effects) only for the row that changed, not for all of them.
 *
 * Plain JSON values only (what the engine returns). Returns `prev` itself when the two are deeply equal.
 */
export function shareStructure<T>(prev: unknown, next: T): T {
  if (prev === next) return next;
  if (typeof prev !== 'object' || typeof next !== 'object' || prev === null || next === null) return next;
  if (Array.isArray(prev) !== Array.isArray(next)) return next;
  if (Array.isArray(next)) {
    const p = prev as unknown[];
    let same = p.length === next.length;
    const out = next.map((n, i) => {
      const s = shareStructure(p[i], n);
      if (s !== p[i]) same = false;
      return s;
    });
    return (same ? prev : out) as T;
  }
  const p = prev as Record<string, unknown>;
  const n = next as Record<string, unknown>;
  const keys = Object.keys(n);
  let same = Object.keys(p).length === keys.length;
  const out: Record<string, unknown> = {};
  for (const k of keys) {
    const s = shareStructure(p[k], n[k]);
    if (s !== p[k] || !(k in p)) same = false;
    out[k] = s;
  }
  return (same ? prev : out) as T;
}

export interface BindOptions {
  /** Whether the screen under a `live` query is on show (keep-alive wrapper); defaults to always. */
  screenActive?: () => (() => boolean) | undefined;
  /** Show a message to the user (toast). Errors of `act` go here. */
  notify: (message: string, action?: { label: string; run: () => void }) => void;
  /** Label of the snackbar Undo action. */
  undoLabel?: string;
  /** Ops that are system-made and never "what the user just did" (skipped by undo targeting). */
  systemKinds?: readonly string[];
  /** Perform an undo of one op (the app decides how, typically a command that voids it). */
  undo?: (op: OpWire) => Promise<unknown>;
}

export interface ActOptions {
  /** Snackbar text on success. */
  message?: string;
  /** Offer Undo in the snackbar (exact op, so it cannot undo something else). */
  undoable?: boolean;
}

/**
 * Run `cb` in a task of its own once the screen change on show has painted: after the active View Transition has
 * finished (or, without one, after the next frame). Heavy work started by a screen change belongs here, never in the
 * transition's update callback, where the page is frozen until it returns.
 */
export function afterTransition(cb: () => void): void {
  const later = () => {
    if (typeof requestAnimationFrame === 'undefined') setTimeout(cb, 0);
    else requestAnimationFrame(() => setTimeout(cb, 0));
  };
  const vt =
    typeof document === 'undefined'
      ? undefined
      : (document as { activeViewTransition?: { finished: Promise<unknown> } }).activeViewTransition;
  if (vt) void vt.finished.then(later, later);
  else later();
}

const inTransition = (): boolean =>
  typeof document !== 'undefined' && !!(document as { activeViewTransition?: unknown }).activeViewTransition;

/** Bind `live` and `act` to an app state. */
export function bindApp<C extends CommandMap>(app: AppState<C>, opts: BindOptions) {
  let lastUndoable: OpWire | undefined;

  function engine(): Engine<C> {
    if (!app.engine) throw new EngineError('internal', 'engine not ready');
    return app.engine;
  }

  /**
   * Read a command result reactively. Re-evaluates when `app.revision` changes (any write, remote op or
   * day rollover). Call during component initialisation:
   *
   *   const list = live((e) => e.query('counter_list', {}));
   *   {list.value?.grand_total}
   */
  function live<T>(
    fn: (e: Engine<C>) => T,
    active: (() => boolean) | undefined = opts.screenActive?.(),
  ): { readonly value: T | undefined; readonly error: string | undefined } {
    type R = { value: T | undefined; error: string | undefined };
    let last: R | undefined;
    // One run per state revision. It is only READ while the screen is on show, so a hidden screen neither
    // recomputes nor re-subscribes. When the screen comes back after the state moved, it shows what it had at once
    // and recomputes in a task of its own after the screen change has painted (see `afterTransition`): the recompute
    // of every query of a tab used to run inside the View Transition update callback, where the page is frozen.
    const computed = $derived.by((): R => {
      void app.revision;
      const e = app.engine;
      if (!e) return { value: undefined, error: undefined };
      try {
        return { value: fn(e), error: undefined };
      } catch (err) {
        return { value: undefined, error: err instanceof Error ? err.message : String(err) };
      }
    });
    let allowed = $state(-1);
    let computedRev = -1;
    let wasHidden = false;
    let deferring = -1;
    const result = $derived.by((): R => {
      const on = !active || active();
      const rev = app.revision;
      if (!on) {
        wasHidden = true;
        if (last) return last;
      } else if (
        allowed !== rev &&
        ((wasHidden && last && rev !== computedRev) || (!last && inTransition()))
      ) {
        // a tab that comes back after the state moved, or a screen that mounts inside the View Transition (its
        // first run): the screen paints with what it has (nothing, for a first run: its empty state) and fills in after
        if (deferring !== rev) {
          deferring = rev;
          afterTransition(() => {
            allowed = rev;
          });
        }
        return last ?? { value: undefined, error: undefined };
      }
      const next = computed;
      computedRev = rev;
      wasHidden = false;
      // Keep the identity of every part of the result that did not change so the screen does not re-render.
      if (last && next.value !== undefined && next.error === undefined && last.error === undefined) {
        const value = shareStructure(last.value, next.value);
        if (value !== last.value) last = { value, error: undefined };
      } else last = next;
      return last;
    });
    return {
      get value() {
        return result.value;
      },
      get error() {
        return result.error;
      },
    };
  }

  /** Run a write command, show a snackbar with Undo, surface errors. Resolves to the output (undefined on error). */
  async function act<N extends CommandName<C>>(
    name: N,
    input: Input<C, N>,
    o: ActOptions = {},
  ): Promise<Output<C, N> | undefined> {
    try {
      const { output, ops } = await engine().callDetailed(name, input);
      const mine = Engine.primaryOp(ops, opts.systemKinds);
      if (o.undoable && mine) lastUndoable = mine;
      if (o.message) {
        opts.notify(
          o.message,
          o.undoable && mine && opts.undo
            ? { label: opts.undoLabel ?? 'Undo', run: () => void undoOp(mine) }
            : undefined,
        );
      }
      return output;
    } catch (e) {
      opts.notify(e instanceof Error ? e.message : String(e));
      return undefined;
    }
  }

  /** Undo one op (or the latest undoable action when none is given). */
  async function undoOp(op?: OpWire): Promise<boolean> {
    const target = op ?? lastUndoable;
    if (!op || op.id === lastUndoable?.id) lastUndoable = undefined;
    if (!target || !opts.undo) return false;
    try {
      await opts.undo(target);
      return true;
    } catch (e) {
      opts.notify(e instanceof Error ? e.message : String(e));
      return false;
    }
  }

  return { live, act, undoOp, engine };
}

/** Wire an engine and sync client into the state: subscriptions, online/offline. Returns a disposer. */
export function attachEngine<C extends CommandMap>(
  app: AppState<C>,
  engine: Engine<C>,
  sync: SyncClient,
  onRemote?: (e: Engine<C>) => void,
): () => void {
  app.engine = engine;
  app.storageKind = engine.store.kind;
  const unsubEngine = engine.subscribe((c) => {
    app.revision = c.revision;
    app.today = c.today;
    if (c.reason === 'remote' || c.reason === 'import') onRemote?.(engine);
  });
  app.sync = sync;
  const unsubSync = sync.subscribe((s) => {
    app.syncStatus = s;
  });
  const on = () => (app.online = true);
  const off = () => (app.online = false);
  if (typeof window !== 'undefined') {
    addEventListener('online', on);
    addEventListener('offline', off);
  }
  app.ready = true;
  app.readyAt = typeof performance === 'undefined' ? 0 : performance.now();
  return () => {
    unsubEngine();
    unsubSync();
    if (typeof window !== 'undefined') {
      removeEventListener('online', on);
      removeEventListener('offline', off);
    }
  };
}

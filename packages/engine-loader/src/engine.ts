import { uuidv7 } from './ids';
import { MemoryOpStore, type OpStore, openStore, type RemoteOp } from './store';
import { civilDate, deviceTimeZone, nextDayBoundary, tzOffsetMinutes } from './time';
import type { AnyCommands, CommandMap, CommandName, Input, OpWire, Output } from './types';
import {
  type CommandDef,
  EngineError,
  loadWasm,
  toEngineError,
  type WasmEngine,
  type WasmImporter,
  type WasmModule,
  type WasmSource,
} from './wasm';

export type ChangeReason = 'init' | 'local' | 'remote' | 'rollover' | 'import' | 'reset';

/** Value of the Svelte-compatible store: bumps whenever the folded state may have changed. */
export interface EngineChange {
  /** Monotonic counter, starts at 0. */
  revision: number;
  reason: ChangeReason;
  /** The current day (`YYYY-MM-DD`, honours the day start hour) when the change happened. */
  today: string;
}

export interface EngineOptions {
  /**
   * The app's generated wasm glue: `() => import('my-wasm/my_wasm.js')` (resolved by the bundler alias).
   * REQUIRED: this is the one place the kit learns which app it runs.
   */
  module: WasmImporter;
  /** Custom op store (tests). Default: IndexedDB `kit-engine` (set `dbName`), memory fallback. */
  store?: OpStore;
  dbName?: string;
  /** Where to load the `.wasm` bytes from (default: the bundler asset next to the glue). */
  wasm?: WasmSource;
  /** Hour (0-23) at which a "day" starts for `today()` and the rollover timer; default 0 (midnight). */
  dayStartHour?: () => number;
  /** Clock (ms since epoch). */
  now?: () => number;
  /** IANA time zone; default the device's (Intl). */
  timeZone?: string;
  /** Pre-chosen device id (tests). Default: persisted, else a fresh UUIDv7. */
  deviceId?: string;
  /** Watch for midnight / day-start rollover (default true). */
  rollover?: boolean;
}

export interface CallResult<C extends CommandMap, N extends CommandName<C>> {
  output: Output<C, N>;
  /** Ops this call wrote (empty for reads and idempotent no-ops). */
  ops: OpWire[];
}

export interface ApplyReport {
  applied: string[];
  duplicates: string[];
  errors: Array<{ index: number; id: unknown; code: string; message: string }>;
}

type Listener = (c: EngineChange) => void;

/**
 * The local-first engine: folds the op log with the WASM core, persists every written op atomically
 * before it becomes visible, and tells subscribers when something changed.
 *
 * It is a Svelte store (`subscribe(run)` calls `run` immediately and returns the unsubscriber).
 */
export class Engine<C extends CommandMap = AnyCommands> {
  readonly deviceId: string;
  readonly timeZone: string;
  /** Registry of commands (name, scope, description, example). */
  readonly registry: readonly CommandDef[];
  private readonly dayStartHour: () => number;
  /** Ops that failed to fold at load/apply time (diagnostics only). */
  readonly rejected: ApplyReport['errors'] = [];

  private readonly defs: Map<string, CommandDef>;
  private core: WasmEngine;
  private readonly wasm: WasmModule;
  private readonly now: () => number;
  private readonly listeners = new Set<Listener>();
  private chain: Promise<unknown> = Promise.resolve();
  private revision = 0;
  /** Raw JSON of recent read commands: valid for one state revision and one minute (hours and days-since move). */
  private readonly qcache = new Map<string, { rev: number; minute: number; raw: string }>();
  private lastToday: string;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private rolloverOn: boolean;
  private disposeDom: (() => void) | undefined;
  private pending = 0;
  private disposed = false;

  private constructor(
    readonly store: OpStore,
    wasm: WasmModule,
    deviceId: string,
    opts: EngineOptions,
    pending: number,
  ) {
    this.wasm = wasm;
    this.core = new wasm.Engine();
    this.deviceId = deviceId;
    this.timeZone = opts.timeZone ?? deviceTimeZone();
    this.now = opts.now ?? (() => Date.now());
    this.registry = JSON.parse(wasm.registry()) as CommandDef[];
    this.defs = new Map(this.registry.map((d) => [d.name, d]));
    this.dayStartHour = opts.dayStartHour ?? (() => 0);
    this.pending = pending;
    this.rolloverOn = opts.rollover ?? true;
    this.lastToday = '';
  }

  /** Load the wasm, open the store, fold the stored op log. */
  static async init<C extends CommandMap = AnyCommands>(opts: EngineOptions): Promise<Engine<C>> {
    // Compiling the wasm and opening IndexedDB do not depend on each other: overlap them.
    const [wasm, store] = await Promise.all([
      loadWasm(opts.module, opts.wasm),
      opts.store ? Promise.resolve(opts.store) : openStore(opts.dbName),
    ]);
    let deviceId = opts.deviceId ?? (await store.getMeta<string>('device_id'));
    if (!deviceId) deviceId = uuidv7((opts.now ?? Date.now)());
    await store.setMeta('device_id', deviceId);
    const e = new Engine<C>(store, wasm, deviceId, opts, await store.pendingCount());
    const ops = await store.loadAll();
    e.foldBatch(ops);
    e.lastToday = e.today();
    e.revision = 0;
    if (e.rolloverOn) e.startRollover();
    return e;
  }

  // ------------------------------------------------------------------ subscription (Svelte store)

  /** Svelte store contract. `run` is called immediately and after every change. */
  subscribe(run: Listener): () => void {
    this.listeners.add(run);
    run(this.change('init'));
    return () => {
      this.listeners.delete(run);
    };
  }

  private change(reason: ChangeReason): EngineChange {
    return { revision: this.revision, reason, today: this.lastToday };
  }

  private bump(reason: ChangeReason): void {
    this.revision++;
    this.lastToday = this.today();
    const c = this.change(reason);
    for (const l of [...this.listeners]) {
      try {
        l(c);
      } catch (e) {
        console.error('[kit] subscriber failed', e);
      }
    }
  }

  get currentRevision(): number {
    return this.revision;
  }

  /** Ops waiting to be uploaded. */
  get pendingOps(): number {
    return this.pending;
  }

  // ------------------------------------------------------------------ commands

  private ctx(): string {
    const now = this.now();
    return JSON.stringify({
      now,
      tz_offset_min: tzOffsetMinutes(now, this.timeZone),
      device: this.deviceId,
      id_base: uuidv7(now),
    });
  }

  private dispatchRaw(name: string, input: unknown): { ops: OpWire[]; output: unknown } {
    try {
      return JSON.parse(this.core.dispatch(name, JSON.stringify(input ?? {}), this.ctx()));
    } catch (e) {
      throw toEngineError(e);
    }
  }

  private foldBatch(ops: OpWire[]): ApplyReport {
    if (!ops.length) return { applied: [], duplicates: [], errors: [] };
    this.qcache.clear(); // whatever was derived before this fold is stale
    let report: ApplyReport;
    try {
      report = JSON.parse(this.core.apply_ops_json(JSON.stringify(ops)));
    } catch (e) {
      throw toEngineError(e);
    }
    for (const err of report.errors) {
      this.rejected.push(err);
      console.warn('[kit] op rejected by the core', err);
    }
    return report;
  }

  /**
   * Run a read command now, synchronously. Throws {@link EngineError} (`code` is stable).
   * Cheap enough to call from `$derived`/effects after every revision.
   */
  query<N extends CommandName<C>>(name: N, input?: Input<C, N>): Output<C, N> {
    const def = this.defs.get(name);
    if (!def) throw new EngineError('unknown_command', `unknown command \`${name}\``);
    if (def.mutation) throw new EngineError('forbidden', `\`${name}\` writes: use call()`);
    // Several components ask the same question (Today, palette, hero...): the wasm derive runs once per state
    // revision and minute, every caller still gets its own parsed copy (nobody can mutate another's result).
    const key = `${name}\0${JSON.stringify(input ?? {})}`;
    const minute = Math.floor(this.now() / 60_000);
    const hit = this.qcache.get(key);
    if (hit && hit.rev === this.revision && hit.minute === minute) {
      return (JSON.parse(hit.raw) as { output: Output<C, N> }).output;
    }
    let raw: string;
    try {
      raw = this.core.dispatch(name, JSON.stringify(input ?? {}), this.ctx());
    } catch (e) {
      throw toEngineError(e);
    }
    if (this.qcache.size > 64) this.qcache.clear();
    this.qcache.set(key, { rev: this.revision, minute, raw });
    return (JSON.parse(raw) as { output: Output<C, N> }).output;
  }

  /** Run several reads against one instant. Result order matches the request. */
  queries(requests: Array<{ name: CommandName<C>; input?: unknown }>): unknown[] {
    try {
      return JSON.parse(this.core.snapshot_queries(JSON.stringify(requests), this.ctx()));
    } catch (e) {
      throw toEngineError(e);
    }
  }

  /**
   * Run any command. Writes are serialised: ops are persisted atomically first, then folded and
   * announced to subscribers. If persistence fails nothing changes.
   */
  async call<N extends CommandName<C>>(name: N, input?: Input<C, N>): Promise<Output<C, N>> {
    return (await this.callDetailed(name, input)).output;
  }

  /** Like {@link call} but also returns the written ops (for exact undo). */
  async callDetailed<N extends CommandName<C>>(name: N, input?: Input<C, N>): Promise<CallResult<C, N>> {
    const def = this.defs.get(name);
    if (!def) throw new EngineError('unknown_command', `unknown command \`${name}\``);
    if (!def.mutation) return { output: this.query(name, input), ops: [] };
    return this.enqueue(async () => {
      const outcome = this.dispatchRaw(name, input);
      if (outcome.ops.length) {
        await this.persistLocal(outcome.ops);
        this.foldBatch(outcome.ops);
        this.bump('local');
      }
      return { output: outcome.output as Output<C, N>, ops: outcome.ops };
    });
  }

  private enqueue<T>(fn: () => Promise<T>): Promise<T> {
    const run = this.chain.then(fn, fn);
    this.chain = run.catch(() => undefined);
    return run;
  }

  private async persistLocal(ops: OpWire[]): Promise<void> {
    try {
      await this.store.appendLocal(ops);
    } catch (e) {
      throw new EngineError('io', `could not save: ${e instanceof Error ? e.message : String(e)}`);
    }
    this.pending += ops.length;
    this.notifyPending();
  }

  // ------------------------------------------------------------------ helpers

  /**
   * The op that best represents "what the user just did" in a call result: the first op that is not a `void`
   * and whose kind is not in `skip` (an app lists its system-generated kinds, for example grants).
   */
  static primaryOp(ops: readonly OpWire[], skip: readonly string[] = []): OpWire | undefined {
    return ops.find((o) => o.kind !== 'void' && !skip.includes(o.kind));
  }

  /** The current civil day (`YYYY-MM-DD`), honouring `dayStartHour` and the device time zone. */
  today(at: number = this.now()): string {
    const shift = this.dayStartHour() * 3_600_000;
    return civilDate(at - shift, tzOffsetMinutes(at, this.timeZone));
  }

  /** Full export (all ops, JSON text) in the portable `<format>` envelope: `{format, version, ops, ...}`. */
  exportJson(format = 'kit-export'): string {
    return JSON.stringify(
      {
        format,
        version: 1,
        exported_at: new Date(this.now()).toISOString(),
        device_id: this.deviceId,
        ops: this.exportOps(),
      },
      null,
      2,
    );
  }

  /**
   * Import an export (or a bare ops array). Known ops are skipped; new ops are stored as local (pending
   * upload) and folded. Returns how many were new.
   */
  async importJson(
    text: string,
  ): Promise<{ imported: number; skipped: number; errors: ApplyReport['errors'] }> {
    let parsed: unknown;
    try {
      parsed = JSON.parse(text);
    } catch (e) {
      throw new EngineError('bad_json', `not valid JSON: ${e instanceof Error ? e.message : String(e)}`);
    }
    const ops = Array.isArray(parsed) ? parsed : (parsed as { ops?: unknown })?.ops;
    if (!Array.isArray(ops)) throw new EngineError('bad_input', 'expected {"ops": [...]} or an array of ops');
    return this.enqueue(async () => {
      const fresh = (ops as OpWire[]).filter((o) => typeof o?.id === 'string' && !this.core.has_op(o.id));
      if (!fresh.length) return { imported: 0, skipped: ops.length, errors: [] };
      const report = this.foldBatch(fresh);
      const accepted = new Set(report.applied);
      const keep = fresh.filter((o) => accepted.has(o.id));
      if (keep.length) {
        await this.persistLocal(keep);
        this.bump('import');
      }
      return { imported: keep.length, skipped: ops.length - keep.length, errors: report.errors };
    });
  }

  /** Verify the sealed hash chain held by the engine (server minted ops only). `{ok, len, head}` or `{ok:false,error}`. */
  verifyChain(): { ok: boolean; len?: number; head?: string; error?: string } {
    return JSON.parse(this.core.verify_chain_json());
  }

  /**
   * What is stored on this device: total ops, how many entities were created and how many ops are "real use" as
   * opposed to what onboarding or a demo seed creates. The app names which op kinds are which; the first-connect
   * dialog uses it to decide between "replace with the server data" and "merge".
   */
  localSummary(kinds: { made?: Iterable<string>; used?: Iterable<string> } = {}): {
    ops: number;
    entities: number;
    activity: number;
  } {
    const ops = this.exportOps();
    const made = new Set(kinds.made ?? []);
    const used = new Set(kinds.used ?? []);
    return {
      ops: ops.length,
      entities: ops.filter((o) => made.has(o.kind)).length,
      activity: ops.filter((o) => used.has(o.kind)).length,
    };
  }

  /** Delete all local data (ops, queue, sync cursor, device id) and start from an empty state. */
  async reset(): Promise<void> {
    await this.enqueue(async () => {
      await this.store.clear();
      await this.store.setMeta('device_id', this.deviceId);
      this.core.free();
      this.core = new this.wasm.Engine();
      this.pending = 0;
      this.rejected.length = 0;
      this.notifyPending();
      this.bump('reset');
    });
  }

  // ------------------------------------------------------------------ sync plumbing (used by SyncClient)

  /** Oldest pending ops, at most `limit`. */
  pendingBatch(limit: number): Promise<OpWire[]> {
    return this.store.pending(limit);
  }

  /** The server accepted (or already had) these ops: stop re-sending them. */
  async markPushed(ids: string[]): Promise<void> {
    await this.store.markPushed(ids);
    this.pending = await this.store.pendingCount();
    this.notifyPending();
  }

  async syncCursor(): Promise<number> {
    return (await this.store.getMeta<number>('sync_cursor')) ?? 0;
  }

  /**
   * Fold ops received from the server. Everything is stored with the new cursor in one transaction
   * first; ops already known are ignored by the core (this includes our own echoed ops).
   */
  async applyRemote(items: RemoteOp[], cursor: number): Promise<ApplyReport> {
    return this.enqueue(async () => {
      await this.store.appendRemote(items, cursor);
      const report = this.foldBatch(items.map((i) => i.op));
      if (report.applied.length) this.bump('remote');
      return report;
    });
  }

  private pendingListeners = new Set<() => void>();
  /** Notified whenever the number of pending ops changes. */
  onPendingChange(fn: () => void): () => void {
    this.pendingListeners.add(fn);
    return () => this.pendingListeners.delete(fn);
  }
  private notifyPending(): void {
    for (const l of [...this.pendingListeners]) l();
  }

  /** Every op folded in the core (HLC order), for diagnostics and tests. */
  exportOps(): OpWire[] {
    return JSON.parse(this.core.export_ops_json());
  }

  get opCount(): number {
    return this.core.op_count();
  }

  // ------------------------------------------------------------------ day rollover

  private startRollover(): void {
    const arm = () => {
      clearTimeout(this.timer);
      const at = this.now();
      const dsh = this.dayStartHour();
      const delay = Math.min(nextDayBoundary(at, dsh, this.timeZone) - at + 1000, 2 ** 31 - 1);
      this.timer = setTimeout(check, delay);
    };
    const check = () => {
      if (this.today() !== this.lastToday) this.bump('rollover');
      arm();
    };
    // Timers sleep with the tab/device: re-check when the page becomes visible again.
    const onVisible = () => {
      if (typeof document === 'undefined' || document.visibilityState === 'visible') check();
    };
    if (typeof document !== 'undefined') document.addEventListener('visibilitychange', onVisible);
    if (typeof window !== 'undefined') window.addEventListener('focus', onVisible);
    this.disposeDom = () => {
      if (typeof document !== 'undefined') document.removeEventListener('visibilitychange', onVisible);
      if (typeof window !== 'undefined') window.removeEventListener('focus', onVisible);
    };
    arm();
  }

  /** Stop timers and release the wasm memory. The engine is unusable afterwards. */
  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    clearTimeout(this.timer);
    this.disposeDom?.();
    this.listeners.clear();
    this.pendingListeners.clear();
    this.store.close();
    this.core.free();
  }
}

/** An op store in memory (tests, previews). */
export function memoryStore(): OpStore {
  return new MemoryOpStore();
}

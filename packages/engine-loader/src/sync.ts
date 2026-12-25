import type { Engine } from './engine';
import type { OpWire } from './types';
import type { RemoteOp } from './store';

/** Wire contract with kit-server (`docs/research/tech.md` section 4). */
export interface PushResponse {
  accepted: string[];
  duplicates: string[];
  server_cursor: number;
}
export interface PullResponse {
  ops: RemoteOp[];
  next_cursor: number;
  has_more: boolean;
}

export type SyncState =
  /** No server configured: the app works fully offline. */
  | 'disabled'
  /** Configured and up to date. */
  | 'idle'
  | 'syncing'
  /** Server unreachable (no network, DNS, server down). Retrying with backoff. */
  | 'offline'
  /** 401/403: the token is wrong or revoked. Retries stop until reconfigured. */
  | 'auth_error'
  /** Unexpected server answer (5xx, malformed). Retrying with backoff. */
  | 'error';

export interface SyncStatus {
  state: SyncState;
  /** Local ops not yet uploaded. */
  pending: number;
  /** Epoch ms of the last completed round trip, or null. */
  lastSyncAt: number | null;
  /** How we learn about remote changes: server push (SSE), periodic polling, or not at all. */
  live: 'sse' | 'polling' | 'off';
  /** Server cursor up to which ops were pulled. */
  cursor: number;
  error?: string;
}

export interface SyncConfig {
  /** Server origin, e.g. `https://app.example.ts.net` ('' = same origin). */
  baseUrl: string;
  token: string;
  /**
   * What the very first sync of a new connection does with what is already on this device:
   * - `merge` (default): push the local ops, pull the server's.
   * - `pull`: discard the local data (ops, queue, cursor) and take the server's data. The first round only pulls:
   *   nothing local is ever pushed before it has finished. The server is never modified by the discard.
   */
  initial?: 'merge' | 'pull';
}

export interface SyncOptions {
  fetch?: typeof fetch;
  now?: () => number;
  /** Ops per push request (default 200). */
  pushBatch?: number;
  /** Ops per pull request (default 500, the server maximum). */
  pullLimit?: number;
  /** Polling period while SSE is not connected (default 30 s). */
  pollMs?: number;
  /** Reconnect/retry backoff: first delay and cap (defaults 1 s and 60 s). */
  backoffMs?: { base: number; max: number };
  /** Jitter source in [0,1) (tests pass a constant). */
  random?: () => number;
  /** Disable the SSE connection (polling only). */
  sse?: boolean;
  /** Debounce between a local write and its upload (default 400 ms). */
  pushDebounceMs?: number;
}

class HttpError extends Error {
  constructor(
    readonly status: number,
    message: string,
    readonly retryAfterMs?: number,
  ) {
    super(message);
  }
}

type StatusListener = (s: SyncStatus) => void;

/**
 * Background sync of the local op log with kit-server. Idempotent by construction: pushes are retried
 * until acknowledged (the server answers `duplicates` for ops it already has) and pulls are cursor based.
 * Also a Svelte store: `subscribe(run)` yields the reactive {@link SyncStatus}.
 */
export class SyncClient {
  private cfg: SyncConfig | null = null;
  private status: SyncStatus = { state: 'disabled', pending: 0, lastSyncAt: null, live: 'off', cursor: 0 };
  private listeners = new Set<StatusListener>();
  private running = false;
  private inFlight: Promise<void> | null = null;
  private again = false;
  private retryTimer: ReturnType<typeof setTimeout> | undefined;
  private pollTimer: ReturnType<typeof setTimeout> | undefined;
  private debounce: ReturnType<typeof setTimeout> | undefined;
  private sseAbort: AbortController | null = null;
  private failures = 0;
  /** True from a `pull` start (or a reset) until the first pull finished: rounds skip the push. */
  private pullOnly = false;
  private sseFailures = 0;
  private unsub: Array<() => void> = [];
  private readonly f: typeof fetch;
  private readonly now: () => number;
  private readonly opt: Required<Omit<SyncOptions, 'fetch' | 'now'>>;

  constructor(
    // biome-ignore lint/suspicious/noExplicitAny: the sync client works with any app's command map
    private readonly engine: Engine<any>,
    opts: SyncOptions = {},
  ) {
    this.f = opts.fetch ?? ((...a) => globalThis.fetch(...a));
    this.now = opts.now ?? (() => Date.now());
    this.opt = {
      pushBatch: opts.pushBatch ?? 200,
      pullLimit: opts.pullLimit ?? 500,
      pollMs: opts.pollMs ?? 30_000,
      backoffMs: opts.backoffMs ?? { base: 1000, max: 60_000 },
      random: opts.random ?? Math.random,
      sse: opts.sse ?? true,
      pushDebounceMs: opts.pushDebounceMs ?? 400,
    };
    this.status.pending = engine.pendingOps;
  }

  // ------------------------------------------------------------------ store

  subscribe(run: StatusListener): () => void {
    this.listeners.add(run);
    run(this.status);
    return () => {
      this.listeners.delete(run);
    };
  }

  get current(): SyncStatus {
    return this.status;
  }

  private set(patch: Partial<SyncStatus>): void {
    const next = { ...this.status, ...patch };
    if (JSON.stringify(next) === JSON.stringify(this.status)) return;
    this.status = next;
    for (const l of [...this.listeners]) l(next);
  }

  // ------------------------------------------------------------------ lifecycle

  /** Set (or clear with `null`) the server and start/stop syncing accordingly. */
  async configure(cfg: SyncConfig | null): Promise<void> {
    this.stop();
    this.cfg = cfg?.token ? { baseUrl: cfg.baseUrl.replace(/\/+$/, ''), token: cfg.token } : null;
    this.failures = 0;
    this.pullOnly = false;
    if (this.cfg && cfg?.initial === 'pull') {
      // Discard first, and hold every push until the pull is done: nothing of this device can reach the server.
      this.pullOnly = true;
      await this.engine.reset();
    }
    this.set({ cursor: await this.engine.syncCursor(), pending: this.engine.pendingOps });
    if (this.cfg) this.start();
    else this.set({ state: 'disabled', live: 'off', error: undefined });
  }

  /**
   * Delete everything stored on this device and pull the server's data again (Settings > Data). The server is not
   * touched. The first round only pulls. Resolves when that round is over.
   */
  async resetAndPull(): Promise<void> {
    if (!this.cfg) throw new Error('not connected to a server');
    const cfg = this.cfg;
    await this.configure({ ...cfg, initial: 'pull' });
    await this.syncNow();
  }

  /** Start syncing (needs {@link configure} with a server first). */
  start(): void {
    if (!this.cfg || this.running) return;
    this.running = true;
    this.set({ state: 'syncing', error: undefined });
    this.unsub.push(
      this.engine.onPendingChange(() => {
        this.set({ pending: this.engine.pendingOps });
        this.schedulePush();
      }),
    );
    if (typeof window !== 'undefined') {
      const online = () => {
        this.failures = 0;
        void this.syncNow();
      };
      const offline = () => this.set({ state: 'offline' });
      window.addEventListener('online', online);
      window.addEventListener('offline', offline);
      this.unsub.push(() => {
        window.removeEventListener('online', online);
        window.removeEventListener('offline', offline);
      });
    }
    void this.syncNow();
    if (this.opt.sse) void this.liveLoop();
    else this.set({ live: 'polling' });
    this.armPoll();
  }

  stop(): void {
    this.running = false;
    clearTimeout(this.retryTimer);
    clearTimeout(this.pollTimer);
    clearTimeout(this.debounce);
    this.sseAbort?.abort();
    this.sseAbort = null;
    for (const u of this.unsub.splice(0)) u();
  }

  private schedulePush(): void {
    if (!this.running || this.status.state === 'auth_error') return;
    clearTimeout(this.debounce);
    this.debounce = setTimeout(() => void this.syncNow(), this.opt.pushDebounceMs);
  }

  private backoff(n: number): number {
    const { base, max } = this.opt.backoffMs;
    const d = Math.min(max, base * 2 ** Math.max(0, n - 1));
    return Math.round(d * (0.5 + this.opt.random() / 2));
  }

  private armPoll(): void {
    clearTimeout(this.pollTimer);
    if (!this.running) return;
    this.pollTimer = setTimeout(() => {
      if (this.status.live !== 'sse' && this.status.state !== 'auth_error') void this.syncNow();
      this.armPoll();
    }, this.opt.pollMs);
  }

  // ------------------------------------------------------------------ one sync round

  /** Push then pull until quiet. Concurrent calls coalesce into one extra round. */
  syncNow(): Promise<void> {
    if (!this.cfg) return Promise.resolve();
    if (this.inFlight) {
      this.again = true;
      return this.inFlight;
    }
    this.inFlight = (async () => {
      try {
        do {
          this.again = false;
          await this.round();
        } while (this.again && this.running && this.status.state !== 'auth_error' && this.failures === 0);
      } finally {
        this.inFlight = null;
      }
    })();
    return this.inFlight;
  }

  private async round(): Promise<void> {
    this.set({ state: 'syncing', pending: this.engine.pendingOps });
    try {
      if (!this.pullOnly) await this.pushAll();
      await this.pullAll();
      if (this.pullOnly) {
        this.pullOnly = false;
        // Anything written on this device while the pull ran goes up in the next round.
        if (this.engine.pendingOps > 0) this.again = true;
      }
      this.failures = 0;
      clearTimeout(this.retryTimer);
      this.set({ state: 'idle', lastSyncAt: this.now(), error: undefined, pending: this.engine.pendingOps });
    } catch (e) {
      this.fail(e);
    }
  }

  private fail(e: unknown): void {
    this.failures++;
    if (e instanceof HttpError && (e.status === 401 || e.status === 403)) {
      this.set({ state: 'auth_error', error: e.message });
      clearTimeout(this.retryTimer);
      return;
    }
    const net = e instanceof TypeError || (e instanceof DOMException && e.name === 'AbortError');
    this.set({ state: net ? 'offline' : 'error', error: e instanceof Error ? e.message : String(e) });
    if (this.running) {
      const wait = e instanceof HttpError && e.retryAfterMs ? e.retryAfterMs : this.backoff(this.failures);
      clearTimeout(this.retryTimer);
      this.retryTimer = setTimeout(() => void this.syncNow(), wait);
    }
  }

  private async pushAll(): Promise<void> {
    for (;;) {
      const batch = await this.engine.pendingBatch(this.opt.pushBatch);
      if (!batch.length) return;
      const res = await this.request<PushResponse>('POST', '/api/v1/sync/push', {
        device_id: this.engine.deviceId,
        ops: batch,
      });
      const done = new Set([...res.accepted, ...res.duplicates]);
      const ids = batch.map((o: OpWire) => o.id).filter((id) => done.has(id));
      if (!ids.length) throw new HttpError(422, `server rejected all ${batch.length} ops of the batch`);
      await this.engine.markPushed(ids);
      this.set({ pending: this.engine.pendingOps });
      if (ids.length < batch.length)
        throw new HttpError(422, `server rejected ${batch.length - ids.length} ops`);
    }
  }

  private async pullAll(): Promise<void> {
    let cursor = await this.engine.syncCursor();
    for (;;) {
      const res = await this.request<PullResponse>(
        'GET',
        `/api/v1/sync/pull?after=${cursor}&limit=${this.opt.pullLimit}`,
      );
      const next = Math.max(cursor, res.next_cursor);
      if (res.ops.length || next !== cursor) {
        await this.engine.applyRemote(res.ops, next);
        cursor = next;
        this.set({ cursor });
      }
      if (!res.has_more) return;
      if (!res.ops.length) return; // defensive: never spin on a misbehaving server
    }
  }

  private headers(extra: Record<string, string> = {}): Record<string, string> {
    return { Authorization: `Bearer ${this.cfg!.token}`, ...extra };
  }

  private async request<T>(method: 'GET' | 'POST', path: string, body?: unknown): Promise<T> {
    const res = await this.f(`${this.cfg!.baseUrl}${path}`, {
      method,
      headers: this.headers(body === undefined ? {} : { 'Content-Type': 'application/json' }),
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    if (!res.ok) {
      const ra = Number(res.headers.get('retry-after'));
      let detail = res.statusText;
      try {
        const j = (await res.json()) as { detail?: string; title?: string };
        detail = j.detail ?? j.title ?? detail;
      } catch {
        /* no body */
      }
      throw new HttpError(
        res.status,
        `HTTP ${res.status}${detail ? `: ${detail}` : ''}`,
        ra > 0 ? ra * 1000 : undefined,
      );
    }
    return (await res.json()) as T;
  }

  // ------------------------------------------------------------------ live updates (SSE)

  private async liveLoop(): Promise<void> {
    while (this.running && this.cfg) {
      if (this.status.state === 'auth_error') {
        this.set({ live: 'off' });
        return;
      }
      const ctl = new AbortController();
      this.sseAbort = ctl;
      try {
        await readSse({
          url: `${this.cfg.baseUrl}/api/v1/sync/events`,
          headers: this.headers({ Accept: 'text/event-stream' }),
          fetch: this.f,
          signal: ctl.signal,
          onOpen: () => {
            this.sseFailures = 0;
            this.set({ live: 'sse' });
            void this.syncNow(); // catch up on whatever we missed while disconnected
          },
          onEvent: (name) => {
            if (name === 'ops-available') void this.syncNow();
          },
        });
      } catch (e) {
        if (ctl.signal.aborted) return;
        if (e instanceof HttpError && (e.status === 401 || e.status === 403)) {
          this.set({ state: 'auth_error', error: e.message, live: 'off' });
          return;
        }
      }
      if (ctl.signal.aborted || !this.running) return;
      this.sseFailures++;
      this.set({ live: 'polling' });
      await sleep(this.backoff(this.sseFailures), ctl.signal);
    }
  }
}

const sleep = (ms: number, signal: AbortSignal): Promise<void> =>
  new Promise((res) => {
    const t = setTimeout(res, ms);
    signal.addEventListener(
      'abort',
      () => {
        clearTimeout(t);
        res();
      },
      { once: true },
    );
  });

/**
 * Minimal SSE reader on top of `fetch` (EventSource cannot send the Authorization header).
 * Resolves when the stream ends, rejects on HTTP errors or network failures.
 */
export async function readSse(o: {
  url: string;
  headers: Record<string, string>;
  fetch: typeof fetch;
  signal: AbortSignal;
  onOpen?: () => void;
  onEvent: (name: string, data: string) => void;
}): Promise<void> {
  const res = await o.fetch(o.url, { headers: o.headers, signal: o.signal });
  if (!res.ok) throw new HttpError(res.status, `HTTP ${res.status} on events`);
  if (!res.body) throw new Error('no stream body');
  o.onOpen?.();
  const reader = res.body.pipeThrough(new TextDecoderStream()).getReader();
  let buf = '';
  let event = 'message';
  let data: string[] = [];
  for (;;) {
    const { value, done } = await reader.read();
    if (done) return;
    buf += value;
    let nl = buf.indexOf('\n');
    while (nl >= 0) {
      const line = buf.slice(0, nl).replace(/\r$/, '');
      buf = buf.slice(nl + 1);
      if (line === '') {
        if (data.length) o.onEvent(event, data.join('\n'));
        event = 'message';
        data = [];
      } else if (line.startsWith('event:')) event = line.slice(6).trim();
      else if (line.startsWith('data:')) data.push(line.slice(5).replace(/^ /, ''));
      nl = buf.indexOf('\n');
    }
  }
}

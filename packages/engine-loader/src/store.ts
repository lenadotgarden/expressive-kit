import type { OpWire } from './types';

/** A remote op as delivered by `GET /sync/pull`. */
export interface RemoteOp {
  seq: number;
  op: OpWire;
}

/**
 * Durable op log. The store never interprets ops; the WASM core does. Every write method is one atomic
 * batch: either all of it is stored or none of it.
 */
export interface OpStore {
  /** Every stored op (any order; the fold is order-insensitive). */
  loadAll(): Promise<OpWire[]>;
  /**
   * Store ops written by this device. They are queued for upload (`pending`) in the given order, in the
   * same transaction. Re-storing an id is harmless.
   */
  appendLocal(ops: OpWire[]): Promise<void>;
  /**
   * Store ops received from the server together with the new pull cursor (one transaction), so a crash can
   * never advance the cursor past ops that were not stored.
   */
  appendRemote(ops: RemoteOp[], cursor: number): Promise<void>;
  /** Oldest-first ops still to upload. */
  pending(limit: number): Promise<OpWire[]>;
  pendingCount(): Promise<number>;
  /** Remove ids from the upload queue (server accepted them or already had them). */
  markPushed(ids: string[]): Promise<void>;
  getMeta<T = unknown>(key: string): Promise<T | undefined>;
  setMeta(key: string, value: unknown): Promise<void>;
  /** Delete everything (ops, queue, meta). */
  clear(): Promise<void>;
  close(): void;
  /** `idb` for IndexedDB, `memory` when nothing is persisted. */
  readonly kind: 'idb' | 'memory';
}

export const DEFAULT_DB_NAME = 'kit-engine';

// ---------------------------------------------------------------------------------------------
// Memory store (tests, SSR, private browsing without IndexedDB)

export class MemoryOpStore implements OpStore {
  readonly kind = 'memory' as const;
  private ops = new Map<string, OpWire>();
  private queue: string[] = [];
  private meta = new Map<string, unknown>();

  async loadAll(): Promise<OpWire[]> {
    return [...this.ops.values()];
  }
  async appendLocal(ops: OpWire[]): Promise<void> {
    for (const op of ops) {
      this.ops.set(op.id, op);
      if (!this.queue.includes(op.id)) this.queue.push(op.id);
    }
  }
  async appendRemote(ops: RemoteOp[], cursor: number): Promise<void> {
    for (const r of ops) if (!this.ops.has(r.op.id)) this.ops.set(r.op.id, r.op);
    this.meta.set('sync_cursor', cursor);
  }
  async pending(limit: number): Promise<OpWire[]> {
    return this.queue
      .slice(0, limit)
      .map((id) => this.ops.get(id))
      .filter((o): o is OpWire => !!o);
  }
  async pendingCount(): Promise<number> {
    return this.queue.length;
  }
  async markPushed(ids: string[]): Promise<void> {
    const s = new Set(ids);
    this.queue = this.queue.filter((i) => !s.has(i));
  }
  async getMeta<T>(key: string): Promise<T | undefined> {
    return this.meta.get(key) as T | undefined;
  }
  async setMeta(key: string, value: unknown): Promise<void> {
    this.meta.set(key, value);
  }
  async clear(): Promise<void> {
    this.ops.clear();
    this.queue = [];
    this.meta.clear();
  }
  close(): void {}
}

// ---------------------------------------------------------------------------------------------
// IndexedDB store

/**
 * Schema history. `MIGRATIONS[i]` upgrades version `i` to `i + 1`; the database version is the length.
 * Never edit an old step: append a new one.
 *
 *  v1: `ops` (keyPath id), `outbox` (autoIncrement, unique index by_id), `meta` (keyPath k).
 */
export const MIGRATIONS: Array<(db: IDBDatabase, tx: IDBTransaction) => void> = [
  (db) => {
    db.createObjectStore('ops', { keyPath: 'id' });
    const outbox = db.createObjectStore('outbox', { keyPath: 'n', autoIncrement: true });
    outbox.createIndex('by_id', 'id', { unique: true });
    db.createObjectStore('meta', { keyPath: 'k' });
  },
];
export const DB_VERSION = MIGRATIONS.length;

interface OpRow {
  id: string;
  op: OpWire;
  seq: number | null;
}

const req = <T>(r: IDBRequest<T>): Promise<T> =>
  new Promise((res, rej) => {
    r.onsuccess = () => res(r.result);
    r.onerror = () => rej(r.error ?? new Error('IndexedDB request failed'));
  });

export class IdbOpStore implements OpStore {
  readonly kind = 'idb' as const;
  private constructor(private db: IDBDatabase) {
    // Another tab upgrading the schema must not be blocked by this connection.
    db.onversionchange = () => db.close();
  }

  /** Open (and migrate) the database. Rejects when IndexedDB is unavailable or blocked. */
  static open(
    name = DEFAULT_DB_NAME,
    factory: IDBFactory | null = globalThis.indexedDB ?? null,
  ): Promise<IdbOpStore> {
    if (!factory) return Promise.reject(new Error('IndexedDB is not available'));
    return new Promise((resolve, reject) => {
      const r = factory.open(name, DB_VERSION);
      r.onupgradeneeded = (ev) => {
        const tx = r.transaction!;
        for (let v = ev.oldVersion; v < DB_VERSION; v++) MIGRATIONS[v]!(r.result, tx);
      };
      r.onsuccess = () => resolve(new IdbOpStore(r.result));
      r.onerror = () => reject(r.error ?? new Error('cannot open IndexedDB'));
      r.onblocked = () => reject(new Error('IndexedDB upgrade blocked by another tab'));
    });
  }

  /** Run `fn` in one transaction; resolves when the transaction has committed. */
  private run<T>(
    stores: string[],
    mode: IDBTransactionMode,
    fn: (tx: IDBTransaction) => Promise<T> | T,
  ): Promise<T> {
    return new Promise((resolve, reject) => {
      const tx = this.db.transaction(stores, mode);
      let out: T;
      tx.oncomplete = () => resolve(out);
      tx.onerror = () => reject(tx.error ?? new Error('IndexedDB transaction failed'));
      tx.onabort = () => reject(tx.error ?? new Error('IndexedDB transaction aborted'));
      Promise.resolve(fn(tx)).then(
        (v) => {
          out = v;
        },
        (e) => {
          try {
            tx.abort();
          } catch {
            /* already finished */
          }
          reject(e);
        },
      );
    });
  }

  async loadAll(): Promise<OpWire[]> {
    const rows = await this.run(['ops'], 'readonly', (tx) =>
      req(tx.objectStore('ops').getAll() as IDBRequest<OpRow[]>),
    );
    return rows.map((r) => r.op);
  }

  appendLocal(ops: OpWire[]): Promise<void> {
    if (!ops.length) return Promise.resolve();
    return this.run(['ops', 'outbox'], 'readwrite', async (tx) => {
      const store = tx.objectStore('ops');
      const outbox = tx.objectStore('outbox');
      const idx = outbox.index('by_id');
      for (const op of ops) {
        const existing = (await req(store.get(op.id))) as OpRow | undefined;
        if (!existing) store.put({ id: op.id, op, seq: null } satisfies OpRow);
        if (!(await req(idx.getKey(op.id)))) outbox.add({ id: op.id });
      }
    });
  }

  appendRemote(ops: RemoteOp[], cursor: number): Promise<void> {
    return this.run(['ops', 'meta'], 'readwrite', async (tx) => {
      const store = tx.objectStore('ops');
      for (const r of ops) {
        const existing = (await req(store.get(r.op.id))) as OpRow | undefined;
        if (!existing) store.put({ id: r.op.id, op: r.op, seq: r.seq } satisfies OpRow);
        else if (existing.seq == null) store.put({ ...existing, seq: r.seq });
      }
      tx.objectStore('meta').put({ k: 'sync_cursor', v: cursor });
    });
  }

  async pending(limit: number): Promise<OpWire[]> {
    return this.run(['ops', 'outbox'], 'readonly', async (tx) => {
      const rows = (await req(tx.objectStore('outbox').getAll(undefined, limit))) as Array<{
        n: number;
        id: string;
      }>;
      const store = tx.objectStore('ops');
      const out: OpWire[] = [];
      for (const r of rows) {
        const row = (await req(store.get(r.id))) as OpRow | undefined;
        if (row) out.push(row.op);
      }
      return out;
    });
  }

  pendingCount(): Promise<number> {
    return this.run(['outbox'], 'readonly', (tx) => req(tx.objectStore('outbox').count()));
  }

  markPushed(ids: string[]): Promise<void> {
    if (!ids.length) return Promise.resolve();
    return this.run(['outbox'], 'readwrite', async (tx) => {
      const outbox = tx.objectStore('outbox');
      const idx = outbox.index('by_id');
      for (const id of ids) {
        const key = await req(idx.getKey(id));
        if (key !== undefined) outbox.delete(key);
      }
    });
  }

  async getMeta<T>(key: string): Promise<T | undefined> {
    const row = await this.run(['meta'], 'readonly', (tx) => req(tx.objectStore('meta').get(key)));
    return (row as { v: T } | undefined)?.v;
  }

  setMeta(key: string, value: unknown): Promise<void> {
    return this.run(['meta'], 'readwrite', (tx) => {
      tx.objectStore('meta').put({ k: key, v: value });
    });
  }

  clear(): Promise<void> {
    return this.run(['ops', 'outbox', 'meta'], 'readwrite', (tx) => {
      tx.objectStore('ops').clear();
      tx.objectStore('outbox').clear();
      tx.objectStore('meta').clear();
    });
  }

  close(): void {
    this.db.close();
  }
}

/** Open IndexedDB, falling back to a memory store (reported through `kind`) when it is unusable. */
export async function openStore(name = DEFAULT_DB_NAME): Promise<OpStore> {
  try {
    return await IdbOpStore.open(name);
  } catch (e) {
    console.warn('[kit] IndexedDB unavailable, data will not be saved:', e);
    return new MemoryOpStore();
  }
}

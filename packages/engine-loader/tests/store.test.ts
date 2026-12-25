import 'fake-indexeddb/auto';
import { describe, expect, it } from 'vitest';
import type { OpWire } from '../src/types';
import { DB_VERSION, IdbOpStore, MemoryOpStore, type OpStore } from '../src/store';

const op = (n: number): OpWire => ({
  id: `0190aaaa-0000-7000-8000-${n.toString(16).padStart(12, '0')}`,
  device: '0190aaaa-0000-7000-8000-0000000000d1',
  hlc: `${String(n).padStart(15, '0')}-00000-d`,
  recorded_at: n,
  occurred_at: n,
  tz_offset_min: 60,
  local_date: '2026-12-19',
  kind: 'feature.used',
  payload: { feature: 'x' },
  v: 1,
});

let dbn = 0;
const stores: Array<[string, () => Promise<OpStore>]> = [
  ['idb', () => IdbOpStore.open(`t-store-${dbn++}`)],
  ['memory', async () => new MemoryOpStore()],
];

describe.each(stores)('%s op store', (_name, open) => {
  it('stores local ops in an ordered upload queue and acknowledges them', async () => {
    const s = await open();
    await s.appendLocal([op(3), op(1), op(2)]);
    expect((await s.loadAll()).map((o) => o.id).sort()).toEqual([op(1).id, op(2).id, op(3).id]);
    expect((await s.pending(10)).map((o) => o.recorded_at)).toEqual([3, 1, 2]); // insertion order
    expect((await s.pending(2)).length).toBe(2);
    expect(await s.pendingCount()).toBe(3);
    await s.appendLocal([op(1)]); // idempotent: not queued twice
    expect(await s.pendingCount()).toBe(3);
    await s.markPushed([op(3).id, 'unknown']);
    expect((await s.pending(10)).map((o) => o.recorded_at)).toEqual([1, 2]);
    await s.markPushed([op(1).id, op(2).id]);
    expect(await s.pendingCount()).toBe(0);
    expect(await s.loadAll()).toHaveLength(3); // acknowledged ops stay in the log
  });

  it('stores remote ops with the cursor in one step and never queues them', async () => {
    const s = await open();
    await s.appendLocal([op(1)]);
    await s.appendRemote(
      [
        { seq: 5, op: op(1) }, // our own echo
        { seq: 6, op: op(2) },
      ],
      6,
    );
    expect(await s.getMeta('sync_cursor')).toBe(6);
    expect(await s.loadAll()).toHaveLength(2);
    expect(await s.pendingCount()).toBe(1); // only op(1) still pending until markPushed
  });

  it('keeps meta values and clears everything', async () => {
    const s = await open();
    await s.setMeta('device_id', 'abc');
    expect(await s.getMeta('device_id')).toBe('abc');
    expect(await s.getMeta('nope')).toBeUndefined();
    await s.appendLocal([op(1)]);
    await s.clear();
    expect(await s.loadAll()).toEqual([]);
    expect(await s.getMeta('device_id')).toBeUndefined();
    expect(await s.pendingCount()).toBe(0);
  });
});

describe('IndexedDB specifics', () => {
  it('persists across connections, versioned schema', async () => {
    const name = 'persist-me';
    const a = await IdbOpStore.open(name);
    await a.appendLocal([op(1), op(2)]);
    await a.setMeta('k', { nested: [1, 2] });
    a.close();
    const b = await IdbOpStore.open(name);
    expect(await b.loadAll()).toHaveLength(2);
    expect(await b.pendingCount()).toBe(2);
    expect(await b.getMeta('k')).toEqual({ nested: [1, 2] });
    b.close();
    const raw = await new Promise<IDBDatabase>((res) => {
      const r = indexedDB.open(name);
      r.onsuccess = () => res(r.result);
    });
    expect(raw.version).toBe(DB_VERSION);
    expect([...raw.objectStoreNames].sort()).toEqual(['meta', 'ops', 'outbox']);
    raw.close();
  });

  it('a batch is atomic: a failing write stores nothing', async () => {
    const s = await IdbOpStore.open('atomic');
    const bad = { ...op(2), payload: { fn: () => 1 } } as unknown as OpWire; // not structured-cloneable
    await expect(s.appendLocal([op(1), bad])).rejects.toBeDefined();
    expect(await s.loadAll()).toEqual([]);
    expect(await s.pendingCount()).toBe(0);
    s.close();
  });

  it('rejects cleanly when IndexedDB is missing', async () => {
    await expect(IdbOpStore.open('x', null)).rejects.toThrow(/not available/);
  });
});

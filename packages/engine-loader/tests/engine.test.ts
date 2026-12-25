import 'fake-indexeddb/auto';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { Engine, type EngineChange } from '../src/engine';
import { IdbOpStore, MemoryOpStore } from '../src/store';
import { EngineError } from '../src/wasm';
import { type CounterEngine, clock, initEngine, NOON } from './helpers';

const engines: CounterEngine[] = [];
const make = async (...a: Parameters<typeof initEngine>) => {
  const e = await initEngine(...a);
  engines.push(e);
  return e;
};
afterEach(() => {
  for (const e of engines.splice(0)) e.dispose();
  vi.useRealTimers();
});
const GHOST = '00000000-0000-7000-8000-00000000ffff';

describe('Engine over the counter domain', () => {
  it('lists the registry and runs a typed command', async () => {
    const e = await make({ now: clock().now });
    expect(e.registry).toHaveLength(12);
    expect(e.registry.find((c) => c.name === 'counter_incr')?.mutation).toBe(true);
    expect(e.registry.find((c) => c.name === 'counter_list')?.mutation).toBe(false);
    expect(e.registry.find((c) => c.name === 'counter_delete')?.needs_confirmation).toBe(true);
    const list = await e.call('counter_list', {});
    expect(list.grand_total).toBe(0);
    expect(e.today()).toBe('2026-12-19');
  });

  it('create, increment, undo (a void op, nothing is deleted)', async () => {
    const e = await make({ now: clock().now });
    const c = await e.call('counter_create', { name: 'Water' });
    const { output, ops } = await e.callDetailed('counter_incr', { counter_id: c.id, by: 3 });
    expect(output.counter.total).toBe(3);
    expect(Engine.primaryOp(ops)?.kind).toBe('counter.incr');
    const before = e.opCount;
    const u = await e.call('counter_undo', { counter_id: c.id });
    expect(u.undone).toBe(output.op_id);
    expect(e.query('counter_get', { counter_id: c.id }).total).toBe(0);
    expect(e.opCount).toBeGreaterThan(before); // the void was appended
  });

  it('typed errors with stable codes; failed calls leave state untouched', async () => {
    const e = await make({ now: clock().now });
    await expect(e.call('counter_incr', { counter_id: GHOST })).rejects.toMatchObject({
      name: 'EngineError',
      code: 'not_found',
    });
    await expect(e.call('counter_create', { name: '  ' })).rejects.toBeInstanceOf(EngineError);
    await expect(e.call('counter_create', {} as never)).rejects.toMatchObject({ code: 'bad_input' });
    expect(e.opCount).toBe(0);
    expect(() => e.query('counter_create' as never, {} as never)).toThrowError(/call\(\)/);
    expect(() => e.query('nope' as never)).toThrowError(/unknown command/);
  });

  it('HLC stays monotonic even when the clock goes backwards, and across reloads', async () => {
    const c = clock();
    const store = new MemoryOpStore();
    const e = await make({ now: c.now, store, deviceId: '0190aaaa-0000-7000-8000-0000000000a1' });
    const h = await e.call('counter_create', { name: 'A' });
    c.t -= 3_600_000; // clock jumps back one hour
    await e.call('counter_incr', { counter_id: h.id });
    await e.call('counter_incr', { counter_id: h.id });
    const hlcs = e.exportOps().map((o) => o.hlc);
    const sorted = [...hlcs].sort();
    expect(new Set(hlcs).size).toBe(hlcs.length);
    expect(sorted).toEqual(hlcs); // export is HLC ordered
    const maxBefore = hlcs.at(-1)!;
    e.dispose();
    c.t -= 86_400_000;
    const e2 = await make({ now: c.now, store });
    expect(e2.opCount).toBe(hlcs.length);
    await e2.call('counter_create', { name: 'after reload' });
    const after = e2.exportOps().map((o) => o.hlc);
    expect(after.at(-1)! > maxBefore).toBe(true);
  });

  it('Svelte store contract: immediate value, revision bumps on writes only', async () => {
    const e = await make({ now: clock().now });
    const seen: EngineChange[] = [];
    const un = e.subscribe((c) => seen.push(c));
    expect(seen).toHaveLength(1);
    expect(seen[0]).toMatchObject({ revision: 0, reason: 'init', today: '2026-12-19' });
    await e.call('counter_list', {});
    expect(seen).toHaveLength(1);
    await e.call('counter_create', { name: 'A' });
    expect(seen).toHaveLength(2);
    expect(seen[1]).toMatchObject({ revision: 1, reason: 'local' });
    un();
    await e.call('counter_create', { name: 'B' });
    expect(seen).toHaveLength(2);
  });

  it('serialises concurrent writes', async () => {
    const e = await make({ now: clock().now });
    await Promise.all(Array.from({ length: 20 }, (_, i) => e.call('counter_create', { name: `C${i}` })));
    expect(e.query('counter_list', {}).counters).toHaveLength(20);
    const ids = e.exportOps().map((o) => o.id);
    expect(new Set(ids).size).toBe(ids.length);
  });

  it('does not change anything when persistence fails', async () => {
    const store = new MemoryOpStore();
    const e = await make({ now: clock().now, store });
    store.appendLocal = async () => {
      throw new Error('disk full');
    };
    await expect(e.call('counter_create', { name: 'x' })).rejects.toMatchObject({ code: 'io' });
    expect(e.opCount).toBe(0);
    expect(e.query('counter_list', {}).counters).toHaveLength(0);
  });

  it('survives a reload through IndexedDB (ops, device id, queue)', async () => {
    const c = clock();
    const s1 = await IdbOpStore.open('t-reload');
    const e1 = await make({ now: c.now, store: s1 });
    const h = await e1.call('counter_create', { name: 'Water' });
    await e1.call('counter_incr', { counter_id: h.id, by: 2 });
    const device = e1.deviceId;
    const state1 = JSON.stringify(e1.query('counter_list', {}));
    const ops1 = e1.opCount;
    e1.dispose();

    const s2 = await IdbOpStore.open('t-reload');
    const e2 = await make({ now: c.now, store: s2 });
    expect(e2.deviceId).toBe(device);
    expect(e2.opCount).toBe(ops1);
    expect(JSON.stringify(e2.query('counter_list', {}))).toBe(state1);
    expect(e2.pendingOps).toBe(ops1);
    await e2.call('counter_undo', { counter_id: h.id });
    expect(e2.query('counter_list', {}).grand_total).toBe(0);
  });

  it('export then import into a fresh engine reproduces the state; re-import is a no-op', async () => {
    const a = await make({ now: clock().now });
    const c = await a.call('counter_create', { name: 'Water' });
    await a.call('counter_incr', { counter_id: c.id, by: 5 });
    const text = a.exportJson('counter-export');
    expect(JSON.parse(text)).toMatchObject({ format: 'counter-export', device_id: a.deviceId });
    const b = await make({ now: clock().now });
    const r = await b.importJson(text);
    expect(r.imported).toBe(a.opCount);
    expect(b.opCount).toBe(a.opCount);
    expect(b.pendingOps).toBe(a.opCount);
    expect(JSON.stringify(b.query('counter_list', {}))).toBe(JSON.stringify(a.query('counter_list', {})));
    const again = await b.importJson(text);
    expect(again.imported).toBe(0);
    await expect(b.importJson('{')).rejects.toMatchObject({ code: 'bad_json' });
    await expect(b.importJson('{"x":1}')).rejects.toMatchObject({ code: 'bad_input' });
  });

  it('computes today from the device time zone and dayStartHour', async () => {
    const c = clock(Date.UTC(2026, 11, 19, 23, 30)); // 00:30 on the 20th in Paris
    const e = await make({ now: c.now });
    expect(e.today()).toBe('2026-12-20');
    let start = 4;
    const late = await make({ now: c.now, dayStartHour: () => start });
    expect(late.today()).toBe('2026-12-19');
    start = 0;
    expect(late.today()).toBe('2026-12-20');
    const tokyo = await make({ now: c.now, timeZone: 'Asia/Tokyo' });
    expect(tokyo.today()).toBe('2026-12-20');
    const la = await make({ now: c.now, timeZone: 'America/Los_Angeles' });
    expect(la.today()).toBe('2026-12-19');
  });

  it('the sealed chain of an engine with no sealed ops verifies', async () => {
    const e = await make({ now: clock().now });
    await e.call('counter_create', { name: 'x' });
    expect(e.verifyChain()).toMatchObject({ ok: true, len: 0 });
  });

  it('reset wipes local data', async () => {
    const e = await make({ now: clock().now });
    await e.call('counter_create', { name: 'x' });
    await e.reset();
    expect(e.opCount).toBe(0);
    expect(e.pendingOps).toBe(0);
    expect(await e.store.loadAll()).toEqual([]);
  });

  it('refreshes subscribers at day rollover (and only then)', async () => {
    vi.useFakeTimers({ now: Date.UTC(2026, 11, 19, 21, 59, 0) }); // 22:59 in Paris
    const e = await make({ rollover: true, now: () => Date.now() });
    const seen: EngineChange[] = [];
    e.subscribe((c) => seen.push(c));
    expect(seen.at(-1)?.today).toBe('2026-12-19');
    await vi.advanceTimersByTimeAsync(30 * 60_000); // 23:29
    expect(seen).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(40 * 60_000); // 00:09 on the 20th
    expect(seen).toHaveLength(2);
    expect(seen[1]).toMatchObject({ reason: 'rollover', today: '2026-12-20' });
    await vi.advanceTimersByTimeAsync(23 * 3_600_000);
    expect(seen).toHaveLength(2);
    await vi.advanceTimersByTimeAsync(2 * 3_600_000);
    expect(seen.at(-1)?.today).toBe('2026-12-21');
  });

  it('rollover honours dayStartHour', async () => {
    vi.useFakeTimers({ now: Date.UTC(2026, 11, 19, 22, 30) }); // 23:30 Paris
    const e = await make({ rollover: true, now: () => Date.now(), dayStartHour: () => 3 });
    const seen: EngineChange[] = [];
    e.subscribe((c) => seen.push(c));
    await vi.advanceTimersByTimeAsync(2 * 3_600_000); // 01:30 Paris, still the 19th
    expect(e.today()).toBe('2026-12-19');
    await vi.advanceTimersByTimeAsync(2 * 3_600_000); // 03:30
    expect(e.today()).toBe('2026-12-20');
    expect(seen.at(-1)?.today).toBe('2026-12-20');
    expect(NOON).toBeGreaterThan(0);
  });
});

describe('device surface of the server tiers', () => {
  it('answers needs_server for prepare and commit commands and lists them as server only', async () => {
    const e = await make({ now: clock().now });
    const by = (n: string) => e.registry.find((c) => c.name === n);
    expect(by('period_close_prepare')?.tier).toBe('prepare');
    expect(by('period_close_approved')?.tier).toBe('commit');
    expect(by('period_close_approved')?.server_only).toBe(true);
    expect(by('counter_incr')?.server_only).toBe(false);
    await expect(e.call('period_close_prepare', { label: '2026-12' })).rejects.toMatchObject({
      code: 'needs_server',
    });
    expect(e.opCount).toBe(0);
  });
});

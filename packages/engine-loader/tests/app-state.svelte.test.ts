// @vitest-environment jsdom
import { flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { CommandMap } from '../../../examples/counter/web/src/generated/types';
import { attachEngine, bindApp, createAppState } from '../src/app-state.svelte';
import { SyncClient } from '../src/sync';
import { clock, initEngine } from './helpers';

const notes: Array<{ message: string; action?: { label: string; run: () => void } }> = [];
const app = createAppState<CommandMap>();
const { live, act, undoOp } = bindApp(app, {
  notify: (message, action) => notes.push({ message, action }),
  undoLabel: 'Undo',
  undo: async (op) => {
    const id = (op.payload as { counter_id: string }).counter_id;
    await app.engine!.call('counter_undo', { counter_id: id });
  },
});
let detach: () => void;

beforeEach(async () => {
  notes.length = 0;
  const engine = await initEngine({ now: clock().now });
  detach = attachEngine(app, engine, new SyncClient(engine));
});
afterEach(() => {
  detach();
  app.engine?.dispose();
  app.sync?.stop();
});

describe('live()', () => {
  it('re-evaluates after writes and reports errors without throwing', async () => {
    let n!: ReturnType<typeof live<number>>;
    let broken!: ReturnType<typeof live<number>>;
    const stop = $effect.root(() => {
      n = live((e) => e.query('counter_list', {}).counters.length);
      broken = live(
        (e) => e.query('counter_get', { counter_id: '00000000-0000-7000-8000-00000000ffff' }).total,
      );
    });
    expect(n.value).toBe(0);
    expect(broken.value).toBeUndefined();
    expect(broken.error).toMatch(/not found/i);
    await act('counter_create', { name: 'x' });
    flushSync();
    expect(n.value).toBe(1);
    stop();
  });

  it('a hidden (kept alive) screen never recomputes, and coming back without a write costs nothing', async () => {
    let on = $state(true);
    let calls = 0;
    let q!: ReturnType<typeof live<number>>;
    const stop = $effect.root(() => {
      q = live(
        (e) => {
          calls++;
          return e.query('counter_list', {}).counters.length;
        },
        () => on,
      );
    });
    expect(q.value).toBe(0);
    expect(calls).toBe(1);
    on = false;
    flushSync();
    await act('counter_create', { name: 'while hidden' });
    flushSync();
    await act('counter_create', { name: 'while hidden 2' });
    flushSync();
    expect(calls).toBe(1); // two writes, nobody was looking: no derive
    expect(q.value).toBe(0); // the last result, not a half-updated one
    on = true;
    flushSync();
    expect(q.value).toBe(0); // it shows what it had at once: the recompute runs after the screen change has painted
    expect(calls).toBe(1);
    await new Promise((r) => setTimeout(r, 60));
    flushSync();
    expect(q.value).toBe(2);
    expect(calls).toBe(2);
    on = false;
    flushSync();
    on = true;
    flushSync();
    expect(q.value).toBe(2);
    expect(calls).toBe(2); // a tab round trip with no write in between costs nothing
    stop();
  });

  it('keeps the identity of everything that did not change when a recompute returns', async () => {
    let q!: ReturnType<typeof live<{ rows: Array<{ id: string; name: string }> }>>;
    const stop = $effect.root(() => {
      q = live((e) => ({
        rows: e.query('counter_list', {}).counters.map((c) => ({ id: c.id, name: c.name })),
      }));
    });
    await act('counter_create', { name: 'a' });
    flushSync();
    const first = q.value?.rows[0];
    await act('counter_create', { name: 'b' });
    flushSync();
    expect(q.value?.rows).toHaveLength(2);
    expect(q.value?.rows.find((r) => r.name === 'a')).toBe(first); // same object: its row does not re-render
    stop();
  });
});

describe('act() and undo', () => {
  it('writes, offers Undo for the exact op, and undoes it', async () => {
    const c = await act('counter_create', { name: 'w' });
    const r = await act('counter_incr', { counter_id: c!.id, by: 2 }, { message: '+2', undoable: true });
    expect(r?.counter.total).toBe(2);
    expect(notes.at(-1)).toMatchObject({ message: '+2', action: { label: 'Undo' } });
    notes.at(-1)!.action!.run();
    await new Promise((r) => setTimeout(r, 30));
    expect(app.engine!.query('counter_get', { counter_id: c!.id }).total).toBe(0);
  });

  it('surfaces failures as a message and resolves to undefined', async () => {
    const r = await act('counter_incr', { counter_id: '00000000-0000-7000-8000-00000000ffff' });
    expect(r).toBeUndefined();
    expect(notes.at(-1)?.message).toMatch(/not found/i);
    expect(await undoOp()).toBe(false);
  });

  it('keeps revision, today and the ready flag in the state holder', async () => {
    expect(app.ready).toBe(true);
    expect(app.today).toBe('2026-12-19');
    const rev = app.revision;
    await act('counter_create', { name: 'r' });
    expect(app.revision).toBe(rev + 1);
  });
});

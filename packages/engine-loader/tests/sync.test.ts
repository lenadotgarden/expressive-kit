import 'fake-indexeddb/auto';
import { afterEach, describe, expect, it } from 'vitest';
import { MemoryOpStore } from '../src/store';
import { SyncClient, type SyncOptions, type SyncStatus } from '../src/sync';
import { FakeSyncServer } from '../src/testing';
import { clock, initEngine, waitFor } from './helpers';

const KINDS = { made: ['counter.create'], used: ['counter.incr'] };
const FAST: SyncOptions = {
  pushDebounceMs: 5,
  pollMs: 60,
  backoffMs: { base: 10, max: 40 },
  random: () => 1,
};

const cleanup: Array<() => void> = [];
afterEach(() => {
  for (const c of cleanup.splice(0)) c();
});

async function client(
  server: FakeSyncServer,
  opts: Partial<SyncOptions> = {},
  eopts: Parameters<typeof initEngine>[0] = {},
) {
  const engine = await initEngine({ now: clock().now, ...eopts });
  const sync = new SyncClient(engine, { fetch: server.fetch, ...FAST, ...opts });
  cleanup.push(() => {
    sync.stop();
    engine.dispose();
  });
  return { engine, sync };
}

const connect = (sync: SyncClient, token = 'secret') =>
  sync.configure({ baseUrl: 'http://fake.local', token });
const state = (sync: SyncClient) => sync.current.state;

describe('SyncClient against the in-process fake server', () => {
  it('is disabled without a server and the app works offline', async () => {
    const server = new FakeSyncServer();
    const { engine, sync } = await client(server);
    await sync.configure(null);
    expect(state(sync)).toBe('disabled');
    await engine.call('counter_create', { name: 'offline' });
    expect(engine.pendingOps).toBe(1);
    expect(server.requests).toEqual([]);
  });

  it('pushes pending ops in batches of 200 and pulls its own echo without duplicating', async () => {
    const server = new FakeSyncServer();
    const { engine, sync } = await client(server, { sse: false, pollMs: 10_000 });
    const c0 = await engine.call('counter_create', { name: 'H' });
    for (let i = 0; i < 3; i++) await engine.call('counter_create', { name: `H${i}` });
    // synthesise 450 more pending ops cheaply through repeated settings changes
    for (let i = 0; i < 450; i++) await engine.call('counter_incr', { counter_id: c0.id });
    const total = engine.pendingOps;
    expect(total).toBeGreaterThan(450);
    await connect(sync);
    await waitFor(() => state(sync) === 'idle' && engine.pendingOps === 0, 8000, 'initial sync');
    const pushes = server.requests.filter((r) => r === 'POST /api/v1/sync/push').length;
    expect(pushes).toBe(Math.ceil(total / 200));
    expect(server.log).toHaveLength(total);
    expect(engine.opCount).toBe(total); // echo did not duplicate anything
    expect(sync.current.cursor).toBe(server.cursor);
    expect(sync.current.lastSyncAt).not.toBeNull();
  });

  it('two devices converge through the server', async () => {
    const server = new FakeSyncServer();
    const a = await client(server, { sse: false }, { deviceId: '0190aaaa-0000-7000-8000-0000000000a1' });
    const b = await client(server, { sse: false }, { deviceId: '0190aaaa-0000-7000-8000-0000000000b1' });
    await connect(a.sync);
    await connect(b.sync);
    const h = await a.engine.call('counter_create', { name: 'Shared' });
    await a.engine.call('counter_incr', { counter_id: h.id });
    await waitFor(() => b.engine.query('counter_list', {}).counters.length === 1, 4000, 'b sees counter');
    await waitFor(() => b.engine.query('counter_list', {}).grand_total === 1, 4000, 'b sees increment');
    // b undoes it; a converges
    await b.engine.call('counter_undo', { counter_id: h.id });
    await waitFor(() => a.engine.query('counter_list', {}).grand_total === 0, 4000, 'a sees undo');
    await waitFor(() => a.engine.pendingOps === 0 && b.engine.pendingOps === 0);
    expect(JSON.stringify(a.engine.query('counter_list', {}))).toBe(
      JSON.stringify(b.engine.query('counter_list', {})),
    );
    expect(a.engine.opCount).toBe(b.engine.opCount);
  });

  it('retries idempotently when the push response is lost', async () => {
    const server = new FakeSyncServer();
    const { engine, sync } = await client(server, { sse: false });
    await engine.call('counter_create', { name: 'x' });
    server.dropResponseOnce();
    await connect(sync);
    await waitFor(() => state(sync) === 'idle' && engine.pendingOps === 0, 4000, 'recovered');
    const pushes = server.requests.filter((r) => r.startsWith('POST')).length;
    expect(pushes).toBeGreaterThanOrEqual(2);
    expect(server.log).toHaveLength(engine.opCount); // no duplicates stored server side
  });

  it('exposes auth failures and stops hammering the server', async () => {
    const server = new FakeSyncServer();
    const { engine, sync } = await client(server, { sse: false, pollMs: 30 });
    await engine.call('counter_create', { name: 'x' });
    await connect(sync, 'wrong');
    await waitFor(() => state(sync) === 'auth_error', 3000, 'auth_error');
    expect(sync.current.error).toMatch(/401/);
    const n = server.requests.length;
    await new Promise((r) => setTimeout(r, 200));
    expect(server.requests.length).toBe(n);
    expect(engine.pendingOps).toBeGreaterThan(0); // nothing lost
    // fixing the token recovers
    await connect(sync, 'secret');
    await waitFor(() => state(sync) === 'idle' && engine.pendingOps === 0, 4000, 'recovered');
  });

  it('shows offline, keeps working locally, and recovers by itself', async () => {
    const server = new FakeSyncServer();
    const { engine, sync } = await client(server, { sse: false });
    await connect(sync);
    await waitFor(() => state(sync) === 'idle');
    server.offline = true;
    await engine.call('counter_create', { name: 'while offline' });
    await waitFor(() => state(sync) === 'offline', 3000, 'offline');
    expect(engine.query('counter_list', {}).counters).toHaveLength(1);
    expect(sync.current.pending).toBeGreaterThan(0);
    server.offline = false;
    await waitFor(() => state(sync) === 'idle' && engine.pendingOps === 0, 4000, 'back online');
    expect(server.log.length).toBe(engine.opCount);
  });

  it('honours Retry-After on 429/5xx and reports error state', async () => {
    const server = new FakeSyncServer();
    const { engine, sync } = await client(server, { sse: false });
    await engine.call('counter_create', { name: 'x' });
    server.failNext(503, 2);
    await connect(sync);
    await waitFor(() => state(sync) === 'error', 3000, 'error state');
    await waitFor(() => state(sync) === 'idle' && engine.pendingOps === 0, 4000, 'recovered');
  });

  it('SSE: a remote write triggers an immediate pull; reconnects with backoff; polling in between', async () => {
    const server = new FakeSyncServer();
    const a = await client(server, { pollMs: 10_000 }, { deviceId: '0190aaaa-0000-7000-8000-0000000000a1' });
    await connect(a.sync);
    await waitFor(() => a.sync.current.live === 'sse', 3000, 'sse connected');
    const b = await client(server, { sse: false }, { deviceId: '0190aaaa-0000-7000-8000-0000000000b1' });
    await connect(b.sync);
    await b.engine.call('counter_create', { name: 'from b' });
    await waitFor(() => a.engine.query('counter_list', {}).counters.length === 1, 3000, 'a got it via sse');
    // proxy cuts the stream: client falls back to polling, then reconnects
    server.dropStreams();
    await waitFor(() => a.sync.current.live !== 'sse', 2000, 'sse lost');
    await waitFor(() => a.sync.current.live === 'sse', 3000, 'sse reconnected');
    await b.engine.call('counter_create', { name: 'second' });
    await waitFor(() => a.engine.query('counter_list', {}).counters.length === 2, 3000, 'a got second');
  });

  it('polling fallback works when SSE is not available', async () => {
    const server = new FakeSyncServer();
    const a = await client(server, { sse: false, pollMs: 40 });
    await connect(a.sync);
    expect(a.sync.current.live).toBe('polling');
    const b = await client(server, { sse: false }, { deviceId: '0190aaaa-0000-7000-8000-0000000000b1' });
    await connect(b.sync);
    await b.engine.call('counter_create', { name: 'poll me' });
    await waitFor(() => a.engine.query('counter_list', {}).counters.length === 1, 3000, 'polled');
  });

  it('persists the cursor: a restarted client resumes instead of re-pulling everything', async () => {
    const server = new FakeSyncServer();
    const store = new MemoryOpStore();
    const a = await client(server, { sse: false }, { store });
    await connect(a.sync);
    await a.engine.call('counter_create', { name: 'x' });
    await waitFor(() => a.engine.pendingOps === 0 && state(a.sync) === 'idle');
    const cursor = server.cursor;
    a.sync.stop();
    const before = server.requests.length;
    const sync2 = new SyncClient(a.engine, { fetch: server.fetch, ...FAST, sse: false });
    cleanup.push(() => sync2.stop());
    await connect(sync2);
    await waitFor(() => state(sync2) === 'idle');
    expect(sync2.current.cursor).toBe(cursor);
    const pulls = server.requests.slice(before).filter((r) => r.startsWith('GET /api/v1/sync/pull'));
    expect(pulls.length).toBeGreaterThan(0);
    expect(a.engine.opCount).toBe(server.log.length);
  });

  it('status is a Svelte store with a stable shape', async () => {
    const server = new FakeSyncServer();
    const { sync } = await client(server, { sse: false });
    const seen: SyncStatus[] = [];
    const un = sync.subscribe((s) => seen.push(s));
    expect(seen[0]).toMatchObject({ state: 'disabled', pending: 0, lastSyncAt: null, live: 'off' });
    await connect(sync);
    await waitFor(() => state(sync) === 'idle');
    expect(seen.map((s) => s.state)).toContain('syncing');
    un();
  });
});

describe('FakeSyncServer', () => {
  it('speaks the wire contract', async () => {
    const s = new FakeSyncServer();
    const h = { Authorization: 'Bearer secret' };
    expect((await s.fetch('http://x/api/v1/sync/pull?after=0', { headers: {} })).status).toBe(401);
    const op = (n: number) => ({ id: `0190aaaa-0000-7000-8000-${n.toString(16).padStart(12, '0')}` });
    const push = async (ops: unknown[]) =>
      (
        await s.fetch('http://x/api/v1/sync/push', {
          method: 'POST',
          headers: h,
          body: JSON.stringify({ device_id: 'd', ops }),
        })
      ).json();
    expect(await push([op(1), op(2)])).toEqual({
      accepted: [op(1).id, op(2).id],
      duplicates: [],
      server_cursor: 2,
    });
    expect(await push([op(2), op(3)])).toEqual({
      accepted: [op(3).id],
      duplicates: [op(2).id],
      server_cursor: 3,
    });
    const page = await (await s.fetch('http://x/api/v1/sync/pull?after=1&limit=1', { headers: h })).json();
    expect(page).toMatchObject({ next_cursor: 2, has_more: true });
    expect(page.ops[0].seq).toBe(2);
  });

  describe('first connect: pull only or merge (two devices)', () => {
    const A = '0190aaaa-0000-7000-8000-0000000000a1';
    const B = '0190aaaa-0000-7000-8000-0000000000b1';

    it('pull: the local data is replaced by the server data and nothing local is ever pushed', async () => {
      const server = new FakeSyncServer();
      const a = await client(server, { sse: false }, { deviceId: A });
      await connect(a.sync);
      const ha = await a.engine.call('counter_create', { name: 'From the server' });
      await a.engine.call('counter_incr', { counter_id: ha.id });
      await waitFor(
        () => a.engine.pendingOps === 0 && server.log.length === a.engine.opCount,
        4000,
        'a pushed',
      );
      const serverBefore = server.log.map((o) => o.op.id);

      // device B holds a different, local only history
      const b = await client(server, { sse: false }, { deviceId: B });
      await b.engine.call('counter_create', { name: 'Only on this device' });
      expect(b.engine.pendingOps).toBeGreaterThan(0);
      const localIds = b.engine.exportOps().map((o) => o.id);
      expect(b.engine.localSummary(KINDS).ops).toBe(localIds.length);

      server.requests.length = 0;
      await b.sync.configure({ baseUrl: 'http://fake.local', token: 'secret', initial: 'pull' });
      await waitFor(() => state(b.sync) === 'idle', 4000, 'b pulled');
      expect(server.requests.filter((r) => r.startsWith('POST'))).toEqual([]); // first sync never pushes
      expect(server.log.map((o) => o.op.id)).toEqual(serverBefore); // server untouched
      const names = b.engine.query('counter_list', {}).counters.map((h) => h.name);
      expect(names).toEqual(['From the server']);
      for (const id of localIds) expect(b.engine.exportOps().some((o) => o.id === id)).toBe(false);
      expect(b.engine.pendingOps).toBe(0);
      expect(b.engine.deviceId).toBe(B);

      // afterwards B is a normal device: its new writes go up
      await b.engine.call('counter_create', { name: 'New on B' });
      await waitFor(
        () => server.log.length === serverBefore.length + 1 && b.engine.pendingOps === 0,
        4000,
        'b pushes',
      );
    });

    it('merge (default): the local ops are pushed and both histories end up on both devices', async () => {
      const server = new FakeSyncServer();
      const a = await client(server, { sse: false }, { deviceId: A });
      await connect(a.sync);
      await a.engine.call('counter_create', { name: 'On the server' });
      await waitFor(() => a.engine.pendingOps === 0);
      const b = await client(server, { sse: false }, { deviceId: B });
      await b.engine.call('counter_create', { name: 'On the phone' });
      await b.sync.configure({ baseUrl: 'http://fake.local', token: 'secret', initial: 'merge' });
      await waitFor(
        () => b.engine.pendingOps === 0 && b.engine.query('counter_list', {}).counters.length === 2,
        4000,
        'merged',
      );
      await waitFor(
        () => a.engine.query('counter_list', {}).counters.length === 2,
        4000,
        'a sees the phone counter',
      );
    });

    it('a write made while the pull runs is kept and pushed afterwards', async () => {
      const server = new FakeSyncServer();
      const a = await client(server, { sse: false }, { deviceId: A });
      await connect(a.sync);
      await a.engine.call('counter_create', { name: 'S' });
      await waitFor(() => a.engine.pendingOps === 0);
      const b = await client(server, { sse: false }, { deviceId: B });
      const cfg = b.sync.configure({ baseUrl: 'http://fake.local', token: 'secret', initial: 'pull' });
      await cfg;
      await b.engine.call('counter_create', { name: 'during' });
      await waitFor(() => b.engine.pendingOps === 0, 4000, 'queue empty');
      expect(server.log.some((o) => JSON.stringify(o.op.payload).includes('during'))).toBe(true);
    });

    it('resetAndPull: wipes this device and re-reads the server, which is not modified', async () => {
      const server = new FakeSyncServer();
      const a = await client(server, { sse: false }, { deviceId: A });
      await connect(a.sync);
      const h = await a.engine.call('counter_create', { name: 'Kept' });
      await a.engine.call('counter_incr', { counter_id: h.id });
      await waitFor(() => a.engine.pendingOps === 0 && server.log.length === a.engine.opCount);
      const before = server.log.map((o) => o.op.id);
      // an unsynced local op that the user chooses to lose
      server.offline = true;
      await a.engine.call('counter_create', { name: 'Never synced' });
      server.offline = false;
      server.requests.length = 0;
      await a.sync.resetAndPull();
      await waitFor(() => state(a.sync) === 'idle', 4000, 'idle');
      expect(server.requests.filter((r) => r.startsWith('POST'))).toEqual([]);
      expect(server.log.map((o) => o.op.id)).toEqual(before);
      expect(a.engine.query('counter_list', {}).counters.map((x) => x.name)).toEqual(['Kept']);
      expect(a.engine.opCount).toBe(before.length);
    });

    it('localSummary tells onboarding data from real use', async () => {
      const server = new FakeSyncServer();
      const { engine } = await client(server, { sse: false });
      expect(engine.localSummary(KINDS)).toEqual({ ops: 0, entities: 0, activity: 0 });
      const h = await engine.call('counter_create', { name: 'x' });
      expect(engine.localSummary(KINDS)).toMatchObject({ entities: 1, activity: 0 });
      await engine.call('counter_incr', { counter_id: h.id });
      expect(engine.localSummary(KINDS).activity).toBe(1);
    });
  });
});

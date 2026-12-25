import type { OpWire } from '../types';

interface Stored {
  seq: number;
  op: OpWire;
}

/**
 * In-process implementation of the sync wire contract (push, pull, SSE events, bearer auth) for tests and
 * offline demos. Pass `server.fetch` to `SyncClient`. Failure injection: `offline`, `failNext`,
 * `dropResponseOnce`.
 */
export class FakeSyncServer {
  readonly log: Stored[] = [];
  /** Requests seen, `METHOD path`. */
  readonly requests: string[] = [];
  token = 'secret';
  /** Throw a network error (TypeError) on every request while true. */
  offline = false;
  /** Answer the next N requests with this status instead of processing them. */
  private failures: Array<{ status: number; retryAfter?: number }> = [];
  private dropAfterProcessing = 0;
  private streams = new Set<ReadableStreamDefaultController<Uint8Array>>();
  /** Max accepted batch (the real server caps at 500). */
  maxBatch = 500;

  get cursor(): number {
    return this.log.length ? this.log[this.log.length - 1]!.seq : 0;
  }

  failNext(status: number, times = 1, retryAfter?: number): void {
    for (let i = 0; i < times; i++) this.failures.push({ status, retryAfter });
  }

  /** Process the next push fully, then fail the response (client must retry; the retry gets duplicates). */
  dropResponseOnce(): void {
    this.dropAfterProcessing++;
  }

  /** Append ops as if another device had pushed them, and tell SSE listeners. */
  injectRemote(ops: OpWire[]): void {
    for (const op of ops) this.insert(op);
    this.notify();
  }

  get streamCount(): number {
    return this.streams.size;
  }

  /** Close every open event stream (simulates a proxy cutting the connection). */
  dropStreams(): void {
    for (const c of this.streams) {
      try {
        c.close();
      } catch {
        /* already closed */
      }
    }
    this.streams.clear();
  }

  private insert(op: OpWire): boolean {
    if (this.log.some((s) => s.op.id === op.id)) return false;
    this.log.push({ seq: this.cursor + 1, op });
    return true;
  }

  private notify(): void {
    const chunk = new TextEncoder().encode(`event: ops-available\ndata: {"cursor":${this.cursor}}\n\n`);
    for (const c of this.streams) c.enqueue(chunk);
  }

  fetch = async (input: RequestInfo | URL, init?: RequestInit): Promise<Response> => {
    if (this.offline) throw new TypeError('Failed to fetch');
    const url = new URL(
      typeof input === 'string' || input instanceof URL ? input : input.url,
      'http://fake.local',
    );
    const method = (init?.method ?? 'GET').toUpperCase();
    this.requests.push(`${method} ${url.pathname}`);
    const fail = this.failures.shift();
    if (fail) {
      const headers = new Headers({ 'content-type': 'application/problem+json' });
      if (fail.retryAfter) headers.set('retry-after', String(fail.retryAfter));
      return new Response(JSON.stringify({ title: `injected ${fail.status}` }), {
        status: fail.status,
        headers,
      });
    }
    const auth = new Headers(init?.headers).get('authorization');
    if (url.pathname !== '/healthz' && auth !== `Bearer ${this.token}`) {
      return json({ title: 'unauthorized', status: 401 }, 401);
    }
    switch (`${method} ${url.pathname}`) {
      case 'GET /healthz':
        return json({ status: 'ok' });
      case 'GET /api/v1/meta':
        return json({ name: 'kit-fake', version: '0.0.0' });
      case 'POST /api/v1/sync/push': {
        const body = JSON.parse(String(init?.body ?? '{}')) as { device_id: string; ops: OpWire[] };
        if (!body.ops || body.ops.length > this.maxBatch) return json({ title: 'batch too large' }, 413);
        const accepted: string[] = [];
        const duplicates: string[] = [];
        for (const op of body.ops) (this.insert(op) ? accepted : duplicates).push(op.id);
        if (accepted.length) this.notify();
        if (this.dropAfterProcessing > 0) {
          this.dropAfterProcessing--;
          throw new TypeError('network connection lost');
        }
        return json({ accepted, duplicates, server_cursor: this.cursor });
      }
      case 'GET /api/v1/sync/pull': {
        const after = Number(url.searchParams.get('after') ?? 0);
        const limit = Math.min(500, Number(url.searchParams.get('limit') ?? 500));
        const rest = this.log.filter((s) => s.seq > after);
        const page = rest.slice(0, limit);
        return json({
          ops: page.map((s) => ({ seq: s.seq, op: s.op })),
          next_cursor: page.length ? page[page.length - 1]!.seq : after,
          has_more: rest.length > page.length,
        });
      }
      case 'GET /api/v1/sync/events': {
        let ctl!: ReadableStreamDefaultController<Uint8Array>;
        const stream = new ReadableStream<Uint8Array>({
          start: (c) => {
            ctl = c;
            this.streams.add(c);
            c.enqueue(new TextEncoder().encode(': connected\n\n'));
          },
          cancel: () => {
            this.streams.delete(ctl);
          },
        });
        init?.signal?.addEventListener('abort', () => {
          this.streams.delete(ctl);
          try {
            ctl.error(new DOMException('aborted', 'AbortError'));
          } catch {
            /* closed */
          }
        });
        return new Response(stream, { headers: { 'content-type': 'text/event-stream' } });
      }
      default:
        return json({ title: 'not found' }, 404);
    }
  };
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
}

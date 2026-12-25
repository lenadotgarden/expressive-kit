import {
  type ActOptions,
  attachEngine,
  bindApp,
  createAppState,
  Engine,
  SyncClient,
} from '@kit/engine-loader';
import { screenActive } from '@kit/router';
import { toast } from '@kit/ui';
import type { CommandMap } from '../generated/types';

/** The one global state of the app: engine, sync status, and the revision counter every `live()` reads. */
export const app = createAppState<CommandMap>();

const bound = bindApp(app, {
  screenActive,
  notify: (message, action) => toast({ message, actionLabel: action?.label, onaction: action?.run }),
  undoLabel: 'Undo',
  // The app decides how to undo: the counter domain undoes the latest increment of a counter.
  undo: async (op) => {
    const id = (op.payload as { counter_id?: string } | undefined)?.counter_id;
    if (id) await bound.engine().call('counter_undo', { counter_id: id });
  },
});

export const { live, act, undoOp, engine } = bound;
export type { ActOptions };

/** Create the engine from the compiled domain, connect sync, mark the app ready. */
export async function boot(opts: { engine?: Engine<CommandMap>; dbName?: string } = {}): Promise<void> {
  try {
    const e =
      opts.engine ??
      (await Engine.init<CommandMap>({
        module: () => import('counter-wasm/counter_wasm.js'),
        dbName: opts.dbName ?? 'counter-engine',
      }));
    attachEngine(app, e, new SyncClient(e as unknown as Engine));
    // Dev and test hook (stripped from production builds): drive the engine from Playwright and the console.
    if (import.meta.env.DEV || import.meta.env.MODE === 'test') {
      (window as unknown as { __counter?: unknown }).__counter = { app, engine: e };
    }
  } catch (err) {
    console.error('[counter] boot failed', err);
    app.bootError = err instanceof Error ? err.message : String(err);
  }
}

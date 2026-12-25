import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import type { CommandMap } from '../../../examples/counter/web/src/generated/types';
import { Engine, type EngineOptions } from '../src/engine';
import { MemoryOpStore } from '../src/store';

/** The counter example compiled to WASM (`npm run wasm -w @kit/example-counter-web`). */
const wasmBytes = readFileSync(
  resolve(import.meta.dirname, '../../../examples/counter/web/wasm/counter_wasm_bg.wasm'),
);

/** 2026-12-19 12:00 UTC */
export const NOON = 1_797_681_600_000;

export function clock(start = NOON) {
  const c = { t: start, now: () => c.t, advance: (ms: number) => (c.t += ms) };
  return c;
}

export type CounterEngine = Engine<CommandMap>;

export function initEngine(opts: Partial<EngineOptions> = {}): Promise<CounterEngine> {
  return Engine.init<CommandMap>({
    module: () => import('counter-wasm/counter_wasm.js') as never,
    wasm: wasmBytes,
    store: new MemoryOpStore(),
    timeZone: 'Europe/Paris',
    rollover: false,
    ...opts,
  });
}

export async function waitFor(
  cond: () => boolean | Promise<boolean>,
  ms = 3000,
  label = 'condition',
): Promise<void> {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (await cond()) return;
    await new Promise((r) => setTimeout(r, 5));
  }
  throw new Error(`timed out waiting for ${label}`);
}

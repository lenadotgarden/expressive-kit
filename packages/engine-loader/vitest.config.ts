import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vitest/config';

const p = (rel: string) => fileURLToPath(new URL(rel, import.meta.url));

// The tests run against the real WASM engine of the counter example (the kit's own test fixture):
// `npm run wasm -w @kit/example-counter-web` builds it (the package pretest does it when missing).
export default defineConfig({
  plugins: [svelte()],
  resolve: {
    conditions: ['browser'],
    alias: [{ find: /^counter-wasm\//, replacement: `${p('../../examples/counter/web/wasm')}/` }],
  },
  test: { environment: 'node', include: ['tests/**/*.test.ts'], testTimeout: 20_000 },
});

import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

const p = (rel: string) => fileURLToPath(new URL(rel, import.meta.url));

export default defineConfig({
  resolve: { alias: [{ find: /^@kit\/ui\/tokens$/, replacement: p('../ui/src/tokens.ts') }] },
  test: {
    environment: 'node',
    include: ['tests/**/*.test.ts'],
    testTimeout: 60_000,
    // @material/material-color-utilities ships extensionless ESM: let Vite transform it.
    server: { deps: { inline: ['@material/material-color-utilities', '@kyralabs/m3e-shapes'] } },
  },
});

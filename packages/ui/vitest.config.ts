import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vitest/config';

export default defineConfig({
  plugins: [svelte()],
  resolve: { conditions: ['browser'] },
  test: {
    environment: 'jsdom',
    include: ['tests/**/*.test.ts'],
    setupFiles: ['tests/setup.ts'],
    // @material/material-color-utilities ships extensionless ESM: let Vite transform it.
    server: { deps: { inline: ['@material/material-color-utilities', '@kyralabs/m3e-shapes'] } },
  },
});

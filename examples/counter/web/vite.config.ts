import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';
import { kitTheme } from '../../../packages/ui/src/vite-plugin.ts';

const p = (rel: string) => fileURLToPath(new URL(rel, import.meta.url));

// In an app that consumes the kit as a submodule the aliases are not needed: npm workspaces link the packages
// (`vendor/kit/packages/*`). They are here so the example runs straight from this repository without a link step.
export default defineConfig({
  plugins: [svelte(), kitTheme({ seed: '#8e4ec6' })],
  resolve: {
    alias: [
      { find: /^@kit\/ui$/, replacement: p('../../../packages/ui/src/index.ts') },
      { find: /^@kit\/ui\/styles\.css$/, replacement: p('../../../packages/ui/src/styles/index.css') },
      { find: /^@kit\/router$/, replacement: p('../../../packages/router/src/index.ts') },
      { find: /^@kit\/native-bridge$/, replacement: p('../../../packages/native-bridge/src/index.ts') },
      { find: /^@kit\/engine-loader$/, replacement: p('../../../packages/engine-loader/src/index.ts') },
      // wasm-bindgen glue + .wasm built by `npm run wasm` (not committed)
      { find: /^counter-wasm\//, replacement: `${p('./wasm')}/` },
    ],
  },
  server: { host: '127.0.0.1', fs: { allow: [p('../../..')] } },
  preview: { host: '127.0.0.1' },
  build: { outDir: 'dist', emptyOutDir: true, target: 'es2022', assetsInlineLimit: 0, sourcemap: false },
});

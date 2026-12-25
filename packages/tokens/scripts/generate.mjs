#!/usr/bin/env node
// Generate design tokens from a seed colour.
//
//   node generate.mjs --seed '#2ea043' [--variant vibrant|expressive|tonalSpot|monochrome] [--contrast 0]
//                     [--motion expressive|standard] [--out ./tokens]
//
// Writes <out>/tokens.css (both schemes, accents, motion) and <out>/tokens.json (roles, shapes, type scale).
// The colour library only ships extensionless ESM, so the TypeScript sources are loaded through Vite's SSR loader
// (the same trick the `kitTheme` Vite plugin of @kit/ui uses).
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const arg = (n, d) => {
  const i = process.argv.indexOf(`--${n}`);
  return i > 0 ? process.argv[i + 1] : d;
};
const seed = arg('seed');
if (seed && !/^#[0-9a-fA-F]{6}$/.test(seed)) {
  console.error('--seed must be #rrggbb');
  process.exit(2);
}
const out = resolve(arg('out', './tokens'));

const { createServer } = await import('vite');
const server = await createServer({
  configFile: false,
  logLevel: 'silent',
  appType: 'custom',
  server: { middlewareMode: true, hmr: false, ws: false },
  optimizeDeps: { noDiscovery: true },
  resolve: { alias: [{ find: /^@kit\/ui\/tokens$/, replacement: resolve(here, '../../ui/src/tokens.ts') }] },
  ssr: { noExternal: ['@material/material-color-utilities', '@kyralabs/m3e-shapes'] },
});
try {
  const mod = await server.ssrLoadModule(resolve(here, '../src/index.ts'));
  const t = mod.generateTokens({
    seed,
    variant: arg('variant'),
    contrast: arg('contrast') === undefined ? undefined : Number(arg('contrast')),
    motion: arg('motion'),
  });
  mkdirSync(out, { recursive: true });
  writeFileSync(resolve(out, 'tokens.css'), t.css);
  const { css: _css, ...json } = t;
  writeFileSync(resolve(out, 'tokens.json'), `${JSON.stringify(json, null, 2)}\n`);
  console.log(
    `wrote ${out}/tokens.css (${t.css.length} B) and tokens.json for seed ${t.seed} (${t.variant})`,
  );
} finally {
  await server.close();
}

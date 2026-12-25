// Bundle budget: gallery entry JS (the shared core every page needs) must stay < 120 KB gzip, fonts excluded.
// Run after `npm run build`:  node scripts/budget.mjs
import { readdirSync, readFileSync } from 'node:fs';
import { gzipSync } from 'node:zlib';

const dir = new URL('../dist/assets/', import.meta.url);
const index = readdirSync(dir).find((f) => /^index-.*\.js$/.test(f));
if (!index) throw new Error('run `npm run build` first');
const gz = (f) => gzipSync(readFileSync(new URL(f, dir))).length;
const entry = gz(index);
const total = readdirSync(dir)
  .filter((f) => f.endsWith('.js'))
  .reduce((n, f) => n + gz(f), 0);
const LIMIT = 120 * 1024;
console.log(
  `core ${(entry / 1024).toFixed(1)} KB gzip, all route chunks ${(total / 1024).toFixed(1)} KB gzip (limit ${LIMIT / 1024} KB for core)`,
);
if (entry > LIMIT) process.exit(1);

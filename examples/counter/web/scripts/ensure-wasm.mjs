// The web build and the tests need the compiled domain; build it once when missing (needs the Rust toolchain).
import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
if (!existsSync(resolve(here, '../wasm/counter_wasm_bg.wasm'))) {
  console.log('wasm/ is missing: building it (npm run wasm)');
  const r = spawnSync('npm', ['run', 'wasm'], { cwd: resolve(here, '..'), stdio: 'inherit' });
  process.exit(r.status ?? 1);
}

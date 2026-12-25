// Builds an app's wasm crate and writes the JS glue + .wasm into <out>/ (gitignored). Generic: the app names its crate.
//
//   node build-wasm.mjs --crate counter-wasm --out ./wasm [--root <cargo workspace root>] [--budget-gz 120000]
//
// Needs: rustup target wasm32-unknown-unknown, and the wasm-bindgen CLI at the SAME version as the crate
// (`=0.2.130`, see the workspace Cargo.toml). Locally the prebuilt release binary lives in ~/.local/bin or
// WASM_BINDGEN; in CI use `taiki-e/install-action` (wasm-bindgen-cli) or `cargo binstall wasm-bindgen-cli@<version>`.
// No wasm-opt step: with binaryen -Oz the raw file shrinks but the gzip/brotli grow, and the web serves compressed bytes.
// The app's workspace must define `[profile.wasm-release]` (see docs/USING-THE-KIT.md).
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { brotliCompressSync, gzipSync } from 'node:zlib';

const arg = (name, def) => {
  const i = process.argv.indexOf(`--${name}`);
  return i > 0 ? process.argv[i + 1] : def;
};
const crate = arg('crate');
if (!crate) throw new Error('usage: build-wasm.mjs --crate <wasm crate> --out <dir> [--root <dir>] [--budget-gz N]');
const name = crate.replaceAll('-', '_');
const findRoot = (dir) => {
  for (let d = dir; d !== dirname(d); d = dirname(d)) {
    if (existsSync(join(d, 'Cargo.toml')) && /^\[workspace\]/m.test(readFileSync(join(d, 'Cargo.toml'), 'utf8'))) return d;
  }
  throw new Error('no cargo workspace found above ' + dir);
};
const root = resolve(arg('root', findRoot(process.cwd())));
const outDir = resolve(arg('out', './wasm'));
const BUDGET_GZ = Number(arg('budget-gz', '200000'));

const run = (cmd, args, opts = {}) => {
  const r = spawnSync(cmd, args, { cwd: root, stdio: 'inherit', ...opts });
  if (r.error || r.status !== 0) {
    throw new Error(`${cmd} ${args.join(' ')} failed${r.error ? `: ${r.error.message}` : ''}`);
  }
};

const wanted = /wasm-bindgen\s*=\s*"=?([0-9.]+)"/.exec(readFileSync(join(root, 'Cargo.toml'), 'utf8'))?.[1];
const cli =
  process.env.WASM_BINDGEN ??
  (existsSync(join(homedir(), '.local/bin/wasm-bindgen'))
    ? join(homedir(), '.local/bin/wasm-bindgen')
    : 'wasm-bindgen');
const got = spawnSync(cli, ['--version'], { encoding: 'utf8' });
if (got.error || (wanted && !got.stdout.includes(wanted))) {
  throw new Error(`wasm-bindgen CLI ${wanted} required, found: ${got.error ? 'none' : got.stdout.trim()}`);
}

run('cargo', [
  'build',
  '-p',
  crate,
  '--target',
  'wasm32-unknown-unknown',
  '--profile',
  'wasm-release',
]);
const target = process.env.CARGO_TARGET_DIR ?? join(root, '.target');
const input = join(target, `wasm32-unknown-unknown/wasm-release/${name}.wasm`);

rmSync(outDir, { recursive: true, force: true });
mkdirSync(outDir, { recursive: true });
run(cli, [
  input,
  '--target',
  'web',
  '--out-dir',
  outDir,
  '--out-name',
  name,
  '--no-typescript',
  '--remove-name-section',
  '--remove-producers-section',
]);

const wasm = join(outDir, `${name}_bg.wasm`);

const raw = readFileSync(wasm);
const gz = gzipSync(raw, { level: 9 }).length;
const br = brotliCompressSync(raw).length;
const glue = readFileSync(join(outDir, `${name}.js`));
const report = {
  raw: raw.length,
  gzip: gz,
  brotli: br,
  glue_raw: glue.length,
  glue_gzip: gzipSync(glue).length,
  budget_gzip: BUDGET_GZ,
};
writeFileSync(join(outDir, 'size.json'), `${JSON.stringify(report, null, 2)}\n`);
console.log(
  `${name}_bg.wasm raw ${raw.length} B, gzip ${gz} B, brotli ${br} B (budget gzip ${BUDGET_GZ} B)`,
);
console.log(`${name}.js raw ${glue.length} B, gzip ${report.glue_gzip} B`);
if (statSync(wasm).size === 0) throw new Error('empty wasm');
if (gz > BUDGET_GZ) {
  console.warn(`WARNING: gzip size ${gz} exceeds the ${BUDGET_GZ} B budget`);
  if (process.env.WASM_BUDGET_STRICT) process.exit(1);
}

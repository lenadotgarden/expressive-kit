# Rules for agents working on expressive-kit

Owner: Léna. Everything in this repository (code, docs, commits) is in English. No emoji, no long dashes.

## Non-negotiables

1. **Generic means generic.** No domain word of any app (habit, streak, XP, invoice, reminder...) in `crates/*` or
   `packages/*`. App specifics enter through traits (`Domain`, `CommandSet`, `ServerApp`) and constants
   (`ServerApp::NAME`, `ENV_PREFIX`, `TOKEN_PREFIX`). If you need an app word, the abstraction is wrong.
2. **The example is the test fixture.** Every public capability is exercised through `examples/counter` (domain crate,
   wasm, server, web, e2e). A feature without a test there, or in the crate's own tests, is not done.
3. **Proven code first.** The code is Lilac's, generalised with the smallest change. Do not rewrite what works; when you
   change behaviour, write it in `docs/LILAC-MIGRATION.md` (what Lilac must change) and `docs/UPGRADING.md`.
4. **One command table.** REST routes, OpenAPI, MCP tools and the WASM surface come from the app's `commands!` table.
   Never add a transport-only capability.
5. **Facts are append-only ops.** Undo is a void op, never a delete. Server-minted facts are _sealed_ ops: hash chained,
   never voidable, corrected only by a new reversing op.
6. **Every public item is documented** (`missing_docs` warns, CI uses `-D warnings`). Public API changes update
   `docs/API.md` and, for traits, `docs/KIT-API-FOR-TULIP.md`.
7. **Disk is tight (about 2 to 5 GB free).** One shared `.target/` at the repository root (already configured),
   `debug = 0`, no `CARGO_TARGET_DIR` elsewhere. Delete `.target/` and `node_modules/` when done. Never leave processes
   running.
8. **Honest status.** Untested or failed means say so. Never fabricate output.

## Environment (dev host: aarch64 NixOS, no root, no docker)

```bash
unset CARGO_TARGET_DIR
export RUSTUP_HOME=/var/lib/hermes/.rustup CARGO_HOME=/var/lib/hermes/.cargo
export PATH=/var/lib/hermes/.cargo/bin:/nix/store/2ga8y6mc459zx4n7khd21r2yazlrxzzx-gcc-wrapper-16.2.0/bin:$PATH
```

- Node 26 and npm on PATH. Python is NOT installed: use node.
- wasm: `rustup target wasm32-unknown-unknown`, wasm-bindgen CLI `0.2.130` in `~/.local/bin` (same version as the
  `wasm-bindgen = "=0.2.130"` pin, the build script checks it).
- Pins that matter: `rusqlite 0.43` (not 0.44), `typescript 6.0.3` (not 7), `.npmrc` has `legacy-peer-deps=true`.
- Playwright: `executablePath` is `/var/lib/hermes/.hermes/tools/chromium-1208/chrome-linux/chrome` (the wrapper, not
  `chrome.bin`; override with `CHROMIUM_PATH`), vite preview bound to `127.0.0.1`. Never `playwright install`.
- SQLCipher (`kit-store` feature `sqlcipher`) is CI only: it needs `make` and perl for the vendored OpenSSL.
- The static musl release build takes minutes and disk: build the example server for the host only, CI does musl.

## Checks before a commit

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --target wasm32-unknown-unknown -p kit-hlc -p kit-oplog -p kit-registry -p kit-wasm-bindings -p counter-domain -p counter-wasm
npm run wasm -w @kit/example-counter-web && npm run check && npx biome ci . && npm test
npm run e2e -w @kit/example-counter-web && npm run e2e -w @kit/ui   # after `npm run build -w @kit/ui`
scripts/smoke-server.sh
cargo deny check
```

## Conventions

- Conventional commits (`feat(oplog): ...`, `fix(server): ...`). Small commits. Semver: 0.1.x patch = no API change.
- Test layout: Rust unit tests next to the code, property tests with `proptest` for anything that must converge,
  integration tests in the example crates. Web: Vitest for logic, Playwright for flows.
- Wire formats and persisted formats (op JSON, SQLite schema, token hashing) change only with a migration and a note in
  `docs/UPGRADING.md`.
- When you add a component to `packages/ui`, add a gallery entry (the gallery e2e checks every page for axe, touch
  targets and overflow).

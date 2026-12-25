# expressive-kit

The shared infrastructure of Léna's local-first apps (Tulip, Lilac, Fern), extracted from the proven code of Lilac:
a Rust core (op log, sync, commands, store, server) and a Svelte 5 design system (Material 3 Expressive), built and
tested on its own through a small example app.

Version 0.1.0. Apache-2.0 OR MIT. Private repository `lenadotgarden/expressive-kit`.

## What is in it

| Path                       | What                                                                                                    | Where it runs |
| -------------------------- | ------------------------------------------------------------------------------------------------------- | ------------- |
| `crates/kit-hlc`           | `Id`, hybrid logical clock, `CivilDate`                                                                 | server, wasm  |
| `crates/kit-oplog`         | append-only op log, `Domain` trait, LWW, void tombstones, convergence, sealed hash-chained ops          | server, wasm  |
| `crates/kit-registry`      | the command table: one source for REST, OpenAPI, MCP and the WASM surface                               | server, wasm  |
| `crates/kit-store`         | SQLite persistence of the log, snapshots, tokens, pairing, push, verified backups, optional SQLCipher   | server        |
| `crates/kit-server`        | axum server: auth with scopes, pairing, rate limits, guards, SSE, Web Push, CLI, backups, static web    | server        |
| `crates/kit-wasm-bindings` | `export_engine!`: the whole wasm-bindgen surface from one line                                          | wasm          |
| `packages/ui`              | `@kit/ui`: the design system, gallery, tests                                                            | web           |
| `packages/tokens`          | `@kit/tokens`: design tokens from one seed colour (CSS and JSON)                                        | build time    |
| `packages/engine-loader`   | `@kit/engine-loader`: generic engine around the app's WASM, op store, sync client, `live`/`act`         | web           |
| `packages/router`          | `@kit/router`: history router, overlay entries, last-tap-wins, View Transitions, keep-alive tabs        | web           |
| `packages/native-bridge`   | `@kit/native-bridge`: Tauri shell bridge (haptics, notifications, widget, deep links), diagnostics ring | web           |
| `examples/counter`         | the toy app that proves the chain: domain, wasm, server, web, e2e                                       | test fixture  |
| `scripts/`                 | `smoke-server.sh`, `deploy-garden.sh`, `ios-install.sh`, `icons.mjs` (generic)                          | CI, hosts     |
| `.github/workflows/`       | the kit CI and reusable workflows (app CI, static musl server, Tauri)                                   | CI            |

The rule: generic means no domain words in the kit. Domain code (what an op means, what a command does) stays in the
apps; the kit only knows traits (`Domain`, `CommandSet`, `ServerApp`).

## Use it

An app vendors the kit as a git submodule at `vendor/kit`, depends on the crates by path and lists
`vendor/kit/packages/*` in its npm workspaces. Step by step with the exact snippets (verified with a throwaway
consumer): [docs/USING-THE-KIT.md](docs/USING-THE-KIT.md).

## Docs

- [ARCHITECTURE](docs/ARCHITECTURE.md): layers, the sync algorithm, sealed ops, decisions and why
- [USING-THE-KIT](docs/USING-THE-KIT.md): how an app consumes it
- [UPGRADING](docs/UPGRADING.md): versioning and how to move an app to a new kit version
- [API](docs/API.md): public API of every crate and package
- [KIT-API-FOR-TULIP](docs/KIT-API-FOR-TULIP.md): exact trait signatures and decisions Tulip must know
- [LILAC-MIGRATION](docs/LILAC-MIGRATION.md): what Lilac must change to consume the kit, and bugs found while reading it
- [AGENTS](AGENTS.md): rules for agents working in this repository

## Develop

```sh
source <env>                         # RUSTUP_HOME / CARGO_HOME / PATH, never set CARGO_TARGET_DIR elsewhere: the repo uses .target
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --target wasm32-unknown-unknown -p kit-hlc -p kit-oplog -p kit-registry -p kit-wasm-bindings -p counter-domain -p counter-wasm
npm install
npm run wasm -w @kit/example-counter-web     # builds the example's WASM (wasm-bindgen CLI 0.2.130)
npm run check && npx biome ci . && npm test
npm run e2e -w @kit/example-counter-web      # Playwright (CHROMIUM_PATH, see AGENTS.md)
npm run e2e -w @kit/ui                       # gallery: 31 tests, axe clean
scripts/smoke-server.sh                      # real process: REST, sync, SSE, MCP, backup, restore (52 checks)
```

Disk is tight on the dev host: one shared `.target` at the repository root, `debug = 0`, and delete `.target` and
`node_modules` when done.

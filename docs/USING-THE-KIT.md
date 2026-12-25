# Using the kit

How an app consumes expressive-kit: a git submodule at `vendor/kit`, cargo path dependencies, npm workspaces.

The commands below were run for real against a throwaway app (a 20 line domain, a wasm crate, a vite web build) and are
copied from that run. The complete reference app is `examples/counter`: when in doubt, copy it.

## 1. Add the submodule

```sh
cd my-app
git submodule add git@github.com:lenadotgarden/expressive-kit.git vendor/kit
git -C vendor/kit checkout v0.1.0            # pin a tag, commit the submodule pointer
git submodule update --init                  # in a fresh clone (CI: `submodules: recursive`)
```

Testing from a local clone instead of GitHub: `git -c protocol.file.allow=always submodule add file:///path/to/expressive-kit vendor/kit`
(git refuses `file://` submodules by default).

## 2. Rust workspace

`Cargo.toml` at the app root. The `exclude` is required: the kit is a workspace of its own and lives inside yours,
without it cargo finds two workspace roots and fails to load your members.

```toml
[workspace]
resolver = "3"
members = ["crates/*"]
exclude = ["vendor/kit"]

[workspace.package]
version = "0.1.0"
edition = "2024"
rust-version = "1.88"
publish = false

[workspace.dependencies]
kit-hlc           = { path = "vendor/kit/crates/kit-hlc" }
kit-oplog         = { path = "vendor/kit/crates/kit-oplog" }
kit-registry      = { path = "vendor/kit/crates/kit-registry" }
kit-store         = { path = "vendor/kit/crates/kit-store", default-features = false }
kit-server        = { path = "vendor/kit/crates/kit-server" }
kit-wasm-bindings = { path = "vendor/kit/crates/kit-wasm-bindings" }
serde      = { version = "1", features = ["derive"] }
serde_json = "1"
wasm-bindgen = "=0.2.130"        # must equal the wasm-bindgen CLI version (the build script checks it)

# Profiles only apply at the workspace root of the app: copy this block.
[profile.wasm-release]
inherits = "release"
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
strip = false          # no strip: wasm-bindgen needs the target_features section

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 4
strip = true
```

Also copy from `vendor/kit`: `rust-toolchain.toml` (same toolchain), and, if you want the same dev ergonomics,
`.cargo/config.toml` (shared `.target`, `debug = 0`) and `deny.toml` (add your own exceptions).
Features of the kit crates: `kit-hlc`/`kit-oplog`/`kit-registry` have `schemars` (JSON Schema, needed by the server and
the type generator) and `openapi`; `kit-store`/`kit-server` have `bundled` (default, SQLite compiled in),
`sqlcipher` (CI only, mutually exclusive with `bundled`) and, for the server, `embed-web`.

The kit crates use their own workspace's dependency versions and lints (cargo resolves `workspace = true` inside the
kit against the kit's `Cargo.toml`); your `Cargo.lock` pins everything.

## 3. The domain crate (the only part that is yours)

A domain is three things: the op payloads, a `Domain` implementation (how an op folds into the state), and a command
table. This is the whole of a working one (it passes `cargo test`; see `examples/counter/crates/counter-domain` for
undo, tombstones, a sealed op, validation and property tests):

```toml
# crates/notes-domain/Cargo.toml
[package]
name = "notes-domain"
version.workspace = true
edition.workspace = true
publish.workspace = true

[dependencies]
kit-hlc.workspace = true
kit-oplog.workspace = true
kit-registry.workspace = true
serde.workspace = true
serde_json.workspace = true
```

```rust
// crates/notes-domain/src/lib.rs
use kit_hlc::Id;
use kit_oplog::{Domain, Op, OpLog, Result, op_kinds};
use kit_registry::{CommandDef, CommandSet, OpCtx, commands, model};
use std::collections::BTreeMap;

model! { pub struct NoteAdd { pub id: Id, pub text: String } pub struct In { pub text: String } pub struct Empty {} pub struct Out { pub texts: Vec<String> } }
op_kinds! { pub enum NoteOp { "note.add" => Add(NoteAdd) } }

#[derive(Default, Clone)] pub struct State { notes: BTreeMap<Id, String> }
pub struct Notes;
impl Domain for Notes {
    type Payload = NoteOp;
    type State = State;
    fn apply(s: &mut State, op: &Op<NoteOp>) -> Result<()> { let NoteOp::Add(a) = &op.kind else { return Ok(()) }; s.notes.insert(a.id, a.text.clone()); Ok(()) }
}
pub struct Ctx(OpCtx);
fn add(_: &OpLog<Notes>, c: &Ctx, i: In) -> Result<(Vec<Op<NoteOp>>, Out)> { let id = c.0.new_id(); Ok((vec![c.0.op(kit_hlc::CivilDate::from_epoch_days(0), NoteOp::Add(NoteAdd { id, text: i.text.clone() }))], Out { texts: vec![i.text] })) }
fn list(l: &OpLog<Notes>, _: &Ctx, _: Empty) -> Result<(Vec<Op<NoteOp>>, Out)> { Ok((vec![], Out { texts: l.state().notes.values().cloned().collect() })) }
commands! { /// Table.
  pub static COMMANDS: [Notes, Ctx] = { note_add, Write, In, Out, add, "Add a note.", r#"{"text":"hi"}"#, KeyRecommended, false; note_list, Read, Empty, Out, list, "List notes.", "{}", Natural, false; } }
impl CommandSet for Notes { type Ctx = Ctx; fn commands() -> &'static [CommandDef<Notes, Ctx>] { COMMANDS } fn make_ctx(_: &OpLog<Notes>, b: OpCtx) -> Ctx { Ctx(b) } }
```

Rules the kit relies on: `apply` is idempotent and order insensitive (key tables by op id, use `LwwMap` for fields,
resolve tombstones at read time with `OpLog::is_voided`), commands are pure (time, ids and device come from the injected
`OpCtx`), nothing here may do IO. Test it with `kit_oplog::testkit::assert_converges` (property test of the fold under
any delivery order).

Drive it without a server or a browser, exactly as the WASM does:

```rust
let mut e = kit_registry::engine::Engine::<Notes>::new();
let ctx = r#"{"now":1797681600000,"tz_offset_min":60,"device":"0190aaaa-0000-7000-8000-0000000000d1","id_base":"0190bbbb-0000-7000-8000-000000000001"}"#;
e.dispatch_apply("note_add", r#"{"text":"hello"}"#, ctx)?;
assert!(e.dispatch("note_list", "{}", ctx)?.contains("hello"));
```

Add the `schemars` and `openapi` features to the domain crate when it is used by a server and by the type generator
(see `counter-domain/Cargo.toml`: `schemars = ["dep:schemars", "kit-registry/schemars"]` and the same for `openapi`),
and an `examples/schemas.rs` printing `kit_registry::schema_document::<Notes>()`.

## 4. The wasm crate (one line)

```toml
# crates/notes-wasm/Cargo.toml
[package]
name = "notes-wasm"
version.workspace = true
edition.workspace = true
publish.workspace = true

[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
notes-domain = { path = "../notes-domain" }
kit-wasm-bindings.workspace = true
wasm-bindgen.workspace = true
```

```rust
// crates/notes-wasm/src/lib.rs
kit_wasm_bindings::export_engine!(notes_domain::Notes);
```

`cargo build -p notes-wasm --target wasm32-unknown-unknown --profile wasm-release` builds (verified). The JS glue comes
from `@kit/engine-loader`'s script (section 6). The counter example's module is 300 003 B raw, 102 651 B gzip.

## 5. The server crate (one file)

```toml
[dependencies]
notes-domain = { path = "../notes-domain", features = ["schemars", "openapi"] }
kit-server.workspace = true
kit-oplog.workspace = true
anyhow = "1"
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
serde_json.workspace = true
```

```rust
// src/main.rs
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    kit_server::cli::run::<notes_server::NotesApp>(None).await   // Some(Assets::from_rust_embed::<Web>()) with embed-web
}
// src/lib.rs
use kit_server::{Alias, ServerApp, Verb};
pub struct NotesApp;
impl ServerApp for NotesApp {
    type Domain = notes_domain::Notes;
    const NAME: &'static str = "notes";          // binary `notes-server`, db `notes.db`, problem type `urn:notes:problem:*`
    const ENV_PREFIX: &'static str = "NOTES";    // NOTES_DATA_DIR, NOTES_LISTEN, ...
    const TOKEN_PREFIX: &'static str = "nts_";
    fn aliases() -> &'static [Alias] { &[/* nicer REST routes over commands, optional */] }
}
```

Everything else is defaulted (`TITLE`, `DESCRIPTION`, MCP resources and prompts, Web Push hooks `validate_push_prefs`
and `due_notifications`, `after_ingest` for server side reactions that mint ops). The full example with aliases, one
MCP resource, one prompt and push is `examples/counter/crates/counter-server`. The integration tests there
(`tests/suites/*.rs`: sync, REST and MCP, push, pairing, security) are written against the example domain and can be
copied as a starting point for yours.

Embedded web (single file deploy): declare `#[derive(rust_embed::RustEmbed)] #[folder = "../../web/dist"] struct Web;` in the
app's binary and pass `Some(kit_server::web::Assets::from_rust_embed::<Web>())`; build with `--features embed-web`.

## 6. npm workspaces and the web app

```json
{
  "name": "my-app",
  "private": true,
  "type": "module",
  "workspaces": ["vendor/kit/packages/*", "web"],
  "devDependencies": { "@biomejs/biome": "2.6.11", "typescript": "~6.0.3" }
}
```

Copy `.npmrc` (`legacy-peer-deps=true`), `tsconfig.base.json` and `biome.json` from the kit. `web/package.json`:

```json
{
  "name": "@my/web",
  "private": true,
  "type": "module",
  "scripts": {
    "wasm": "node ../vendor/kit/packages/engine-loader/scripts/build-wasm.mjs --crate notes-wasm --out ./wasm",
    "gen:types": "node ../vendor/kit/packages/engine-loader/scripts/gen-types.mjs --package notes-domain --out src/generated/types.ts",
    "gen:types:check": "node ../vendor/kit/packages/engine-loader/scripts/gen-types.mjs --package notes-domain --out src/generated/types.ts --check",
    "build": "vite build"
  },
  "dependencies": {
    "@kit/engine-loader": "*",
    "@kit/native-bridge": "*",
    "@kit/router": "*",
    "@kit/ui": "*"
  },
  "devDependencies": {
    "@sveltejs/vite-plugin-svelte": "7.3.3",
    "svelte": "5.61.1",
    "svelte-check": "4.8.1",
    "vite": "8.4.4"
  }
}
```

`npm install` links `node_modules/@kit/*` to `vendor/kit/packages/*` (verified: five symlinks). The packages export their
TypeScript and Svelte sources, so Vite compiles them with your app (`svelte.config.js` with `runes: true`, as in the
example). `web/vite.config.ts`:

```ts
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';
import { kitTheme } from '@kit/ui/vite-plugin'; // inlines the theme CSS and the no-flash bootstrap in index.html

export default defineConfig({
  plugins: [svelte(), kitTheme({ seed: '#2ea043' })],
  resolve: {
    alias: [{ find: /^notes-wasm\//, replacement: `${new URL('./wasm', import.meta.url).pathname}/` }],
  },
  server: { fs: { allow: ['..'] } }, // the kit lives outside web/
});
```

Boot (see `examples/counter/web/src/lib/app.ts`):

```ts
import '@kit/ui/styles.css';
import { Engine, SyncClient, attachEngine, bindApp, createAppState } from '@kit/engine-loader';
import type { CommandMap } from './generated/types'; // npm run gen:types

export const app = createAppState<CommandMap>();
export const { live, act } = bindApp(app, {
  notify: (m, a) => toast({ message: m, actionLabel: a?.label, onaction: a?.run }),
});
const engine = await Engine.init<CommandMap>({ module: () => import('notes-wasm/notes_wasm.js') });
attachEngine(app, engine, new SyncClient(engine));
```

Add `declare module 'notes-wasm/notes_wasm.js';` to a `.d.ts` (the glue is generated and not committed). Routes:
`defineRoutes(table, notFound)`, `configureRouter({...})`, `startRouter()` from `@kit/router`; screens read with
`live((e) => e.query('note_list', {}))` and write with `await act('note_add', { text }, { message: 'Added' })`.

Verified with the throwaway consumer: `npm install` then `npm run build -w web` (vite build) succeeded with
`@kit/ui` (`Button`, `Card`, `kitTheme`), `@kit/router` and `@kit/engine-loader` imported through the workspace links.

## 7. Scripts, CI, deploy

- `vendor/kit/scripts/smoke-server.sh <path to notes-server>` with `KIT_APP=notes KIT_TOKEN_PREFIX=nts_` and
  `SMOKE_CREATE_CMD`, `SMOKE_CREATE_INPUT`, `SMOKE_LIST_CMD`, `SMOKE_OP_KIND`, `SMOKE_OP_PAYLOAD` describing one write,
  one read and one wire op of your domain: a real process, 52 checks (REST, scopes, idempotency, sync, SSE, MCP, tokens,
  backup, restore, restart).
- `vendor/kit/scripts/deploy-garden.sh` (variables `KIT_APP`, `NOTES_DEPLOY_BASE`, `NOTES_HEALTH_URL`, ...): releases
  directory, pre-deploy backup, atomic symlink flip, health wait, automatic rollback, `--rollback`.
- `vendor/kit/scripts/ios-install.sh` (variables `KIT_ROOT`, `KIT_BUNDLE_ID`, `KIT_APP_TITLE`, `KIT_TAURI_DIR`), and
  `node vendor/kit/scripts/icons.mjs --src web/icons --out web/public` for the PWA icons.
- CI: call the reusable workflows (the kit repository must allow it under Settings, Actions, Access):

```yaml
jobs:
  ci:
    uses: lenadotgarden/expressive-kit/.github/workflows/reusable-ci.yml@v0.1.0
    with: { wasm-crate: notes-wasm, web-workspace: "@my/web" }
  server:
    uses: lenadotgarden/expressive-kit/.github/workflows/reusable-server.yml@v0.1.0
    with: { app: notes, token-prefix: nts_, script: vendor/kit/scripts/smoke-server.sh }
```

The same job definitions run for the kit itself on the counter example. The Tauri workflow
(`reusable-tauri.yml`) is copied from Lilac and is not exercised by the kit CI (the example has no native shell).

- Docker: `examples/counter/Dockerfile` (scratch image, one static binary plus the web dist, non-root, self probing
  `HEALTHCHECK`).

## 8. Checklist for a new app

1. Submodule, workspace `exclude`, path dependencies, profiles.
2. Domain crate: payloads (`op_kinds!`), `Domain`, commands (`commands!`), convergence property test.
3. wasm crate (one line), server crate (`ServerApp`), integration tests copied from the example.
4. Web: workspaces, `build-wasm.mjs`, `gen-types.mjs`, `kitTheme`, routes, screens with `live` and `act`.
5. `smoke-server.sh` and the reusable CI workflows.
6. Write down your domain in your repo: the kit knows nothing about it.

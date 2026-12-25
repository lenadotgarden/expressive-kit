# Architecture

The kit is the part of Lilac that is not about habits: how facts are recorded, merged, stored, served and shown. It is
split so that each piece can be used, tested and replaced on its own.

```
                 app crates                                       web app
   +----------------------------------+                +-----------------------------+
   |  domain  (Domain + CommandSet)   |                |  screens (Svelte 5)         |
   |  server  (ServerApp, 1 file)     |                |  routes, i18n, app logic    |
   |  wasm    (export_engine!, 1 line)|                +--------------+--------------+
   +----+---------+---------+---------+                               |
        |         |         |                  @kit/ui  @kit/router  @kit/engine-loader  @kit/native-bridge
   kit-registry  kit-store  kit-wasm-bindings                          |        @kit/tokens (build time)
        |         |         |                                          |
        +----+----+         |                                    app's WASM = domain + kit-registry
             |              |                                    + kit-oplog + kit-hlc (wasm32)
         kit-oplog     kit-server (axum)
             |
          kit-hlc
```

## Crates

- **kit-hlc**: `Id` (128 bit, UUID shaped, no `uuid` dependency), `Hlc` / `HlcClock`, `CivilDate`. Pure, no IO.
  The HLC text form sorts like the logical order: `PPPPPPPPPPPPPPP-CCCCC-<device id>`.
- **kit-oplog**: `Op<P>` (the fact), `Domain` (what an app supplies), `OpLog<D>` (the replica), `LwwMap`, `Tombstones`,
  `ChainHead` / `verify_chain` (sealed ops), `testkit` (`assert_converges`, `Rng`). Pure, compiles to wasm32.
- **kit-registry**: `CommandDef` / `commands!` (typed commands with scope, idempotency, confirmation flag, example),
  `Registry<D>` (dispatch with scope checks), `Catalog` (schemas, computed once), the JSON `Engine<D>` that the wasm
  surface wraps. Features `schemars` (JSON Schema) and `openapi` (utoipa).
- **kit-store**: SQLite. The op table (with the seal columns), meta, tokens, pairing codes, push subscriptions,
  idempotency keys, snapshots, verified backups, migrations. Features `bundled` (default) and `sqlcipher`
  (mutually exclusive, CI only).
- **kit-server**: `AppState<D>` (store plus the in-memory `OpLog`, one write lock), the axum router, CLI
  (`serve token pair backup restore export import openapi verify healthcheck`), nightly backup, Web Push scheduler,
  SSE, MCP over streamable HTTP (rmcp), OpenAPI 3.1, static web with SPA fallback.
- **kit-wasm-bindings**: the macro `export_engine!(MyDomain)` generating `Engine`, `registry()`, `version()`.

## Ops and sync (kept from Lilac)

- A **fact** is an op: `{id, device, hlc, recorded_at, occurred_at, tz_offset_min, local_date, kind, payload, v, seal?}`.
  Ops are never edited or deleted. Undo is a `void` style op that tombstones another op (`Domain::tombstone_target`);
  voiding a void restores the target.
- `Domain::apply` folds one op into the state. It must be **idempotent and order insensitive**: tables keyed by op id,
  last-writer-wins registers keyed by HLC (`Lww`, `LwwMap`), sums over live facts. `OpLog` handles duplicates (same id,
  same content: ignored; same id, other content: `op_conflict`), tombstones, and the clock rules.
- Validation at the door (`OpLog::ingest`): kind length, payload size (16 KiB), tz offset range, HLC at most 24 h in the
  future, the HLC device equals the op device, the payload of a known kind parses (unknown kinds are accepted verbatim
  as `RawPayload`, so an old server never drops the ops of a newer client).
- Sync: a device keeps its ops in IndexedDB and pushes the ones the server has not acknowledged (`POST /sync/push`,
  idempotent by op id); it pulls everything after its cursor (`GET /sync/pull?after=`). The cursor is the server's
  append sequence, gap free because duplicates burn no sequence number. SSE (`/sync/events`) only says "ops available";
  the client then pulls. Two devices that exchanged the same set of ops have the same state whatever the order.
- First connect: `initial: 'pull'` replaces the device's data with the server's and pushes nothing; `'merge'` pushes and
  pulls.

## Sealed ops (new in the kit, needed by Tulip)

Some facts must have one total order and be tamper evident: invoice numbers, closed periods, anything an auditor
reads. Drafts converge by set union and LWW; they cannot give a gap free sequence.

- `Domain::class(&payload) -> OpClass::{Draft, Sealed}`. A **sealed op** may only be appended by the server
  (`Origin::Server`). A client push that carries a sealed kind or a `seal` field is refused (`sealed_forbidden`).
- The server mints the next link: `Seal { seq, prev_hash, hash }`, `hash = sha256(prev_hash, seq, canonical(op))`,
  `seq` starting at 1 and `prev_hash` of the first link `GENESIS_HASH` (64 zeros). The chain is stored in the
  `ops.seal_*` columns with unique indexes; a clash fails loudly (plain `INSERT`, not `OR IGNORE`).
- Sealed ops are never voidable. A mistake is corrected by a new op that reverses it (a credit note).
- Verification: `kit_oplog::verify_chain`, `Store::verify_chain`, `GET /api/v1/chain`, the `verify` CLI command, the
  restore path and server startup (a database whose chain does not verify is refused). Replicas fold sealed ops with
  `Origin::Replica`, which re-checks the hash and the position.
- Drafts and sealed ops interleave in HLC order for reading; the chain order is the order of `seal.seq`.

## Commands

One table per app (`commands!`). Each entry: name, scope (`read`, `write`, `admin`), input and output types (their JSON
Schema comes from `schemars`), a description written for an LLM, an example input, idempotency
(`Natural`, `KeyRecommended`, `KeyRequired`) and `needs_confirmation`.

- REST: `POST /api/v1/commands/{name}` for every entry, plus the app's `Alias` table for nicer routes. The
  `Idempotency-Key` header replays the first answer for 24 h (the same key with another body is a conflict); a
  destructive command needs `X-Confirm: true`.
- MCP: every entry is a tool and `tools/list` equals the table; a destructive tool needs the boolean argument
  `confirm`; resources and prompts come from `ServerApp::mcp_resources` / `mcp_prompts`.
- WASM: `Engine.dispatch(name, input, ctx)` returns `{ops, output}` without applying, `dispatch_apply` applies, reads go
  through `snapshot_queries`. The same code runs on the device and on the server.
- Commands never read a clock or generate randomness: the caller injects `CtxEnv {now, tz_offset_min, device, id_base}`.

## Server guards (from Lilac's security audit)

Per token rate limit, a per address failed authentication limiter, bounded SSE streams (total and per token), body limits
per route class, a Host allow-list and an Origin check on `/mcp` (DNS rebinding), a push endpoint allow-list, security
headers, a request body timeout, private store files (`0600`), secrets compared in constant time, tokens stored as
SHA-256, pairing codes single use with a short TTL and their own limiter, an idempotency table bounded in rows and age.

## Web packages

- `@kit/ui`: Material 3 Expressive on Svelte 5: tokens (colour from a seed through HCT, shape, type, spring motion turned
  into CSS `linear()`), about 45 components, overlay history (sheets and dialogs own history entries), haptics hook,
  view transition helper, data visualisation (heatmap, calendar, bar chart, sparkline), a gallery whose e2e checks axe,
  48 px touch targets and overflow on every page, light and dark.
- `@kit/tokens`: the build time face of the same definitions: `generateTokens({seed})` and a CLI.
- `@kit/engine-loader`: `Engine` (wasm load, IndexedDB op store, serialised writes, subscribers, day rollover),
  `SyncClient` (push, pull, SSE, backoff, first connect), `AppState` with `bindApp` giving `live()` and `act()`.
- `@kit/router`: History API router: one entry per page, overlay entries that are not pages, last tap wins while a View
  Transition is pending, scroll restore, keep-alive pool for top level tabs, prefetch, edge swipe back.
- `@kit/native-bridge`: feature detecting bridge to the Tauri shell (no-ops in a browser) and the diagnostics ring.

## Decisions and why

- **Six crates, not one**: wasm needs the pure ones only; the server needs the rest; apps pick. Features are limited to
  `schemars`, `openapi`, `bundled`, `sqlcipher`, `embed-web`.
- **App identity at compile time** (`ServerApp::NAME`, `ENV_PREFIX`, `TOKEN_PREFIX`), so no app name can leak into a
  shared crate and CLI and environment names cannot be mistyped at runtime.
- **Config is a table** (`OPTIONS` and `Config::from_env`): flag, then `<PREFIX>_*` environment, then default.
- **Embedded web is inverted**: the app declares its `rust_embed` type and passes it in, so the kit does not know where the
  app's `web/dist` is.
- **The server keeps the full `OpLog` in memory** (as Lilac does): reads are folds, no SQL schema per domain. Fine for
  hundreds of thousands of ops; the snapshot table is there for when it is not.
- **Kit and apps are separate repositories joined by a submodule and path dependencies**: one commit of the kit per app,
  upgrades are reviewed diffs (docs/UPGRADING.md).

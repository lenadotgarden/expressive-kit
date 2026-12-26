---

## id: API

Public API of the kit, one section per crate or package. The source is the reference (`cargo doc`, every public item is
documented); this page says where things are and how they fit. Signatures for the traits an app implements are in
`KIT-API-FOR-TULIP.md`.

## Crates

### kit-hlc

`Id` (UUIDv7 text), `Hlc` and `HlcClock` (text form `{physical:015}-{counter:05}-{device}`, so text order is time
order), `CivilDate` and `UtcMs`. No time zone database.

### kit-oplog

- `Op<P>` with `entity_id: Option<Id>`, `seal: Option<Seal>`, wire form `OpWire` (unknown kinds keep `kind` and
  `payload` verbatim, `RawPayload`).
- `Domain`: `Payload`, `State`, `apply`, `validate`, `validate_op`, `class` (`OpClass::{Draft, Sealed}`),
  `seal_policy` (`SealPolicy`), `http_status(code)`, `apply_undoable`, `SNAPSHOT_FORMAT`.
- `OpLog<D>`: `apply(op, Origin)` (`Client`, `Server`, `Replica`), `speculate(ops, origin, f)` (validate against the
  state a batch would produce, then roll back through the undo log), `checkpoint` and `rollback`, `seal`, `snapshot`
  and `from_snapshot`, `verify_chain`, `chain_head`.
- `CoreError::new(code, message)` with open string codes, `StatusMapper`, `set_status_mapper`.
- Hash chain: `verify_chain(ops)`, `canonical_json`, `GENESIS_HASH`.
- `testkit`: helpers for domain tests (convergence under shuffled delivery).

### kit-registry

- `commands!` table macro: `name, Scope, InputType, OutputType, handler, doc, example, Idempotency, needs_confirmation`
  followed by optional modifiers (`prepares`, `consumes_confirmation`, `commit`, `external`, `tier`, `capability`,
  `human_for_agents`, `errors`, `server_only`, `entity_scoped`, `mcp_hints`).
- `CommandSet`: `commands()`, `make_ctx`, `effects_of`, `derive`. `Registry::<D>::dispatch`, `dispatch_checked`,
  `dispatch_scoped`, `check_caller`, `check_entity`, `visible`.
- `Caller { kind: CallerKind::{Human, Agent, Integration}, scope, can_commit, entities, capabilities, opts }`.
- `Tier::{Read, Draft, Prepare, Commit, Admin, External}`, `Confirm`, `McpHints`.
- `CommandOutcome { ops, output, effects }`, `SideEffect { kind, key, payload }`, `OpCtx::effect`.
- `Catalog` and `CommandMeta`: the same table with JSON schemas, used by OpenAPI, MCP and the web surface.

### kit-store

- `Store::open`, `open_with(path, &StoreOptions { key, app_migrations })`, `open_encrypted` and `rekey` (feature
  `sqlcipher`, CI only), `KeySource::{File, Credential}`.
- `Store::write(|tx| ..)` runs app SQL and `tx.append_ops`, `tx.idempotency_put`, `tx.outbox_enqueue`,
  `tx.confirmation_create` / `confirmation_consume`, `tx.access_log_append`, `tx.create_abort_triggers(table,
  predicate, message)` and `tx.create_append_only(table)` in one transaction. `Store::read(|conn| ..)` for queries.
- Tokens: `create_token`, `create_token_with(&NewToken)`, `find_token`, `list_tokens`, `revoke_token`; secrets are
  stored as SHA-256 only (`tokens::hash_token`, `generate_token(prefix)`).
- `ConfirmationStore` (`create`, `peek`, and `Tx::confirmation_consume(id, command, input_hash, now)`): single use, ten minute TTL (`CONFIRMATION_TTL_MS`), bound to the hash of the prepared input.
- Outbox: `outbox_due`, `outbox_stats`, done, retry, dead.
- Snapshots: `snapshot_put`, `snapshot_latest`, `snapshot_prune`, with metadata (chain anchor).
- Backups: `backup_to`, `backup_verified` (`VACUUM INTO` plus `integrity_check` plus chain re-verification).

### kit-server

- `ServerApp` (`Domain`, `NAME`, `ENV_PREFIX`, `TOKEN_PREFIX`, `PROBLEM_URN_PREFIX`, `SEALED_REJECT_CODE`,
  `store_migrations`, `run_effect`, `approval_url`, `aliases`, `mcp_resources`, `mcp_prompts`, `after_ingest`, push
  hooks).
- `ServerBuilder::<D>`: `embedded`, `authed_routes`, `public_routes`, `command` (extra clap subcommand), `tier_budgets`,
  `ready_check`, `job`, `artifact_encryptor`, `backup_policy`, `redactor`, `backoff`, `backup_debounce`, `access_log`,
  `snapshot_every`, then `run()`, `run_from(args)`, `open(config, clock, ids)` for tests.
- `scheduler::Job` (`every`, `cron("0 3 * * *")` in the configured time zone, `at_start`), `AppState::run_job(name)`,
  `job_stats()`.
- `backup::{RotationPolicy, ArtifactEncryptor}`, `AppState::0.backup_soon(reason)` (coalesced by the debounce window).
- `redact::{redact_tokens, compose, RedactingWriter}`; `metrics::Metrics`.

HTTP surface (all under bearer authentication unless noted):

| Route                                                                         | What                                                                                  |
| ----------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| `GET /healthz`, `GET /readyz`                                                 | liveness, readiness (open)                                                            |
| `GET /metrics`                                                                | Prometheus text (admin)                                                               |
| `GET /api/v1/meta`, `/chain`                                                  | version, counts, chain head                                                           |
| `POST /api/v1/commands/{name}`                                                | run a command, answer `{output, ops_applied, cursor}`; `Idempotency-Key`, `X-Confirm` |
| `GET /api/v1/sync/pull`, `/sync/events`, `POST /sync/push`                    | op log sync, SSE                                                                      |
| `GET/POST /api/v1/tokens`, `DELETE /tokens/{id}`, `POST /pair`, `/pair/claim` | tokens and pairing (pairing: a human who may commit)                                  |
| `POST /api/v1/commit-grant`, `GET /api/v1/devices`, `DELETE /api/v1/devices/{id}` | short lived commit token; list and sign out devices                                   |
| `POST /api/v1/admin/backup`, `GET /export`, `POST /import`                    | admin                                                                                 |
| `/api/v1/push/*`                                                              | Web Push                                                                              |
| `/mcp`                                                                        | MCP streamable HTTP, stateless; `tools/list` is filtered per caller                   |
| `/docs`, `/api/v1/openapi.json`                                               | API reference                                                                         |

CLI (`<app>-server`): `serve` (default), `token create|list|revoke`, `pair`, `backup`, `restore`, `export`, `import`,
`openapi`, `verify`, `healthcheck`, `--version`, plus the app's own subcommands. Every option has a flag and an
environment variable `<ENV_PREFIX>_<NAME>`; boolean variables use `SetTrue` with `FalseyValueParser` (`0`, `false`,
`no` and `off` mean false).

### kit-wasm-bindings

`export_engine!(Domain)` generates the wasm-bindgen surface: `version`, `registry`, an `Engine` class with
`apply_ops_json`, `dispatch`, `dispatch_apply`, `snapshot_queries`, `export_ops_json`, `op_count`, `max_hlc`, `has_op`,
`verify_chain_json`. The wasm-bindgen CLI version is pinned (`=0.2.130`) and checked by the build script.

## Packages

| Package              | Entry points                                                                                 |
| -------------------- | -------------------------------------------------------------------------------------------- |
| `@kit/ui`            | components of the design system, motion, shapes, overlay, icons, styles, the gallery harness |
| `@kit/tokens`        | seed colour to Material 3 Expressive tokens as CSS and JSON                                  |
| `@kit/engine-loader` | `Engine.init`, `SyncClient`, `bindApp`, op store, outbox                                     |
| `@kit/router`        | history router, overlays, keep-alive tabs                                                    |
| `@kit/native-bridge` | Tauri bridge, diagnostics ring buffer                                                        |

The packages are source level (Svelte, TypeScript); each has a `src/index.ts` that is its public surface.

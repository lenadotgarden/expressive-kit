# Kit API for Tulip

Exact signatures (copied from the code at the 0.1.0 commit) and the decisions Tulip's architect needs to reconcile its
design with the kit. Everything here compiles and is exercised by `examples/counter`.

## What Tulip gets without writing it

Op log with HLC and convergence, tombstone undo, sealed (server minted, hash chained) ops, command registry generating
REST, OpenAPI and MCP and the wasm surface, SQLite store with verified backups, an axum server with auth scopes, pairing,
rate limits, SSE and Web Push, `@kit/ui` and the web packages. What Tulip writes: payload types, `Domain`, commands,
`ServerApp`, screens.

## Crates and what runs where

```
kit-hlc -> kit-oplog -> kit-registry -> kit-wasm-bindings          (compile to wasm32)
                    \-> kit-store -> kit-server                     (host only)
```

## The domain trait (kit-oplog)

```rust
pub trait Domain: Sized + 'static {
    type Payload: OpPayload;
    type State: Default + Clone + Send + Sync;

    /// Fold ONE op into the state. Must be idempotent and order insensitive for drafts.
    fn apply(state: &mut Self::State, op: &Op<Self::Payload>) -> Result<()>;

    /// Extra validation of an op coming from outside (called by `OpLog::ingest`, before `apply`).
    fn validate(_log: &OpLog<Self>, _op: &Op<Self::Payload>, _origin: Origin) -> Result<()> { Ok(()) }

    /// Draft (default) or Sealed. Sealed ops can only be appended by the server and are hash chained.
    fn class(_payload: &Self::Payload) -> OpClass { OpClass::Draft }

    /// If this payload is a void (undo) of another op, the target id. Tombstones are tracked by the log.
    fn tombstone_target(_payload: &Self::Payload) -> Option<Id> { None }
}

pub trait OpPayload: Clone + PartialEq + std::fmt::Debug + Send + Sync + 'static {
    fn kind(&self) -> &str;
    fn to_json(&self) -> serde_json::Value;
    fn from_parts(kind: &str, payload: serde_json::Value) -> Result<Self>;
}
// Generate it: op_kinds! { pub enum T { "kind.name" => Variant(Struct), ... } }
// (adds `T::KNOWN`, and `Unknown { kind, payload }` so older replicas keep unknown ops verbatim)

pub enum OpClass { Draft, Sealed }
pub enum Origin { Client, Server, Replica }   // untrusted push / server minted / trusted replay (fold, restore)
```

Contract of `apply`: called once per distinct op id, in any order, possibly after later ops. Keep tables keyed by op id
and LWW registers keyed by `op.hlc`; resolve voids at read time with `OpLog::is_voided(&op_id)`. Do not look at the
wall clock. Property test it with `kit_oplog::testkit::assert_converges::<D, _>(&ops, shuffles, seed, observe)`.

## The op

```rust
pub struct Op<P> {
    pub id: Id,
    pub device: Id,
    pub hlc: Hlc,                 // total order (physical ms, counter u16, device); text sorts like the order
    pub recorded_at: UtcMs,       // device wall clock at write time (i64 ms)
    pub occurred_at: UtcMs,       // when the fact happened (may be backdated by the command)
    pub tz_offset_min: i16,       // UTC offset in force when written, so DST never rewrites history
    pub local_date: CivilDate,    // the civil day of the fact in that offset
    pub kind: P,                  // the typed payload; wire form is {kind: "...", payload: {...}}
    pub v: u16,                   // OP_VERSION = 1
    pub seal: Option<Seal>,       // Some(..) only on sealed ops
}
pub struct Seal { pub seq: u64, pub prev_hash: String, pub hash: String }   // hex sha256, 64 chars
```

Wire JSON (`OpWire`): `{id, device, hlc, recorded_at, occurred_at, tz_offset_min, local_date, kind, payload, v, seal?}`.
Limits: kind at most 64 bytes, payload at most 16 KiB, HLC at most 24 h in the future, `|tz_offset_min| <= 1440`.

## Sealed ops (what Tulip needs for invoices, closed periods, anything audited)

- A kind is sealed when `Domain::class` says so. The **server** gives it its place in the chain; nobody else can.
- `hash = sha256(prev_hash || seq || canonical_json(op without seal))`, `seq` from 1, `prev_hash` of link 1 is
  `GENESIS_HASH` (64 zeros). Canonical JSON: keys sorted, no whitespace (`kit_oplog::canonical_json`).
- Gap free and unique by construction: the only unique index is on `seal_seq` (columns `seal_seq`, `seal_prev`,
  `seal_hash`; `seal_prev` and `seal_hash` are plain columns), written with a plain `INSERT`.
- **Never voidable**: `OpLog::apply` of a void whose target is sealed returns `conflict` (HTTP 409;
  `kit-oplog/src/log.rs`, exercised by `examples/counter/crates/counter-domain/tests/domain.rs`). Correct with a new op
  (credit note).
- Drafts still converge by set union and LWW; a draft may reference a sealed op by id.
- Which ops the server seals: every sealed op minted by a **command executed on the server** (REST, MCP) and every op
  returned by the `ServerApp::after_ingest` hook. A client that pushes a sealed kind or a `seal` field gets
  `sealed_forbidden` for that op (the rest of the batch is stored).
- A sealed command evaluated in the browser (wasm `dispatch`) returns an UNSEALED op, as a preview. Applying it to the
  local engine fails with `chain_broken`. So a sealed command must be run against the server (online only): mark it
  `server_only()` (implied by the prepare, commit and external tiers) and the browser surface answers `needs_server`.
- Replicas (browsers) receive sealed ops through pull like any other op and fold them with `Origin::Replica`, which
  re-verifies hash and position. `Engine.verifyChain()` (TypeScript) and `kit_oplog::verify_chain` report.

```rust
pub const GENESIS_HASH: &str = "000...0";   // 64 zeros
pub struct ChainHead { pub seq: u64, pub hash: String }       // fields public
impl ChainHead {
    pub fn genesis() -> Self;
    pub fn check_next<P: OpPayload>(&self, op: &Op<P>) -> Result<()>;   // ChainBroken on a wrong seq / prev_hash / hash
    pub fn advance<P: OpPayload>(&mut self, op: &Op<P>);
    pub fn seal<P: OpPayload>(&self, op: Op<P>) -> Op<P>;               // server only: fills `seal`
}
pub struct ChainReport { pub len: u64, pub head: ChainHead }
pub fn verify_chain<'a, P: OpPayload>(ops: impl IntoIterator<Item = &'a Op<P>>) -> Result<ChainReport>;
pub fn link_hash<P: OpPayload>(prev_hash: &str, seq: u64, op: &Op<P>) -> String;
pub fn canonical_json(v: &serde_json::Value) -> String;
// OpLog: pub fn seal(&self, op) -> Op<P>; pub fn chain_head(&self) -> &ChainHead;
// Store: pub fn verify_chain<P: OpPayload>(&self) -> Result<ChainReport>; pub fn chain_head(&self) -> Result<ChainHead>;
// HTTP: GET /api/v1/chain -> {ok, len, head, error?};  CLI: `<app>-server verify`
```

Errors: `CoreError::{ChainBroken, SealedForbidden, ...}` with stable codes `chain_broken`, `sealed_forbidden`.

## The log

```rust
impl<D: Domain> OpLog<D> {
    pub fn new() -> Self;
    pub fn from_ops<I: IntoIterator<Item = Op<D::Payload>>>(ops: I, origin: Origin) -> Result<Self>;
    pub fn ingest(&mut self, op: Op<D::Payload>, origin: Origin, now_ms: i64) -> Result<Applied>;  // guards, then apply
    pub fn apply(&mut self, op: Op<D::Payload>, origin: Origin) -> Result<Applied>;                // no envelope guards
    pub fn state(&self) -> &D::State;
    pub fn op(&self, id: &Id) -> Option<&Op<D::Payload>>;
    pub fn ops(&self) -> impl Iterator<Item = &Op<D::Payload>>;
    pub fn ops_by_hlc(&self) -> Vec<&Op<D::Payload>>;
    pub fn op_count(&self) -> usize;
    pub fn max_hlc(&self) -> Hlc;
    pub fn is_voided(&self, target: &Id) -> bool;
    pub fn is_live(&self, id: &Id) -> bool;
    pub fn live_payload(&self, id: &Id) -> Option<&D::Payload>;
    pub fn tombstones(&self) -> &Tombstones;
    pub fn seal(&self, op: Op<D::Payload>) -> Op<D::Payload>;
    pub fn chain_head(&self) -> &ChainHead;
}
pub enum Applied { New, Duplicate }     // a duplicate with other content is Err(OpConflict)
// Helpers for state: Lww<T>, LwwMap<K, T> { set(key, hlc, value) -> bool, get, stamp, iter, len }, Tombstones
```

## Commands (kit-registry)

```rust
pub trait CommandSet: Domain {
    type Ctx;                                                   // what handlers see besides the log
    fn commands() -> &'static [CommandDef<Self, Self::Ctx>];
    fn make_ctx(log: &OpLog<Self>, base: OpCtx) -> Self::Ctx;   // wrap OpCtx, add derived data (today, settings)
    fn ctx_from_env(log: &OpLog<Self>, env: CtxEnv) -> Self::Ctx { /* default */ }
}

pub struct CtxEnv { pub now: UtcMs, pub tz_offset_min: i16, pub device: Id, pub id_base: Id }   // injected by the caller
impl OpCtx {
    pub fn new(env: CtxEnv, max_hlc: Hlc) -> Self;
    pub fn new_id(&self) -> Id;                  // deterministic from id_base, counter increments
    pub fn tick(&self) -> Hlc;                   // next HLC, above everything seen
    pub fn op<P: OpPayload>(&self, local_date: CivilDate, kind: P) -> Op<P>;
    pub fn op_at<P: OpPayload>(&self, occurred_at: UtcMs, local_date: CivilDate, kind: P) -> Op<P>;
}

// handler type of a table row:
pub type Typed<D, C, I, O> = fn(&OpLog<D>, &C, I) -> Result<(Vec<Op<<D as Domain>::Payload>>, O)>;

commands! {
    /// doc of the table
    pub static COMMANDS: [MyDomain, MyCtx] = {
        // name, scope, Input, Output, handler, "LLM description", r#"{"example":"input"}"#, Idempotency, needs_confirmation;
        invoice_create, Write, CreateIn, InvoiceCard, invoice_create, "Create a draft invoice.", r#"{...}"#, KeyRecommended, false;
        invoice_issue,  Admin, IssueIn,  IssueOut,    invoice_issue,  "Issue: seals the number.", r#"{...}"#, KeyRequired, false;
    }
}
pub enum Scope { Read, Write, Admin }                         // token scopes; Admin >= Write >= Read
pub enum Idempotency { Natural, KeyRecommended, KeyRequired } // KeyRequired: REST/MCP refuse without Idempotency-Key
pub struct ExecOpts { pub confirmed: bool, pub has_idempotency_key: bool }
```

Input and output types derive through `model! { pub struct X { .. } }` (serde plus `schemars::JsonSchema` plus
`utoipa::ToSchema` under the features). Names of a table row are `stringify!` of the first identifier, so command names
are snake_case Rust identifiers and are the wire names (REST path segment, MCP tool, wasm `dispatch` name).

Behaviour: `Registry::dispatch(log, ctx, name, input_json)` returns `CommandOutcome { ops, output, effects }` without applying.
The server then seals sealed ops, persists, folds, notifies SSE. An idempotent no-op returns no ops. Errors are
`CoreError` with stable `code()` and `http_status()`: `unknown_command`, `bad_input`, `invalid_value`, `not_found`,
`conflict`, `op_conflict`, `invalid_op`, `forbidden`, `confirmation_required`, `idempotency_key_required`,
`hlc_in_future`, `chain_broken`, `sealed_forbidden`, `needs_confirmation`, `needs_server`, `confirmation_not_found`,
`confirmation_expired`, `confirmation_consumed`, `confirmation_mismatch`. Codes are open strings (`CoreError::new(code, ..)`).

The response of a command is the `Executed` struct of `kit-server/src/app.rs`; the tests of the counter example read
it the same way.

REST: `POST /api/v1/commands/{name}` (body = input) returns `{output, ops_applied, cursor}`; headers `Idempotency-Key`
and `X-Confirm: true`. The app's `Alias` table adds friendly routes. MCP tool arguments equal the input; destructive
tools take `confirm: true`.

## The server (kit-server)

```rust
pub trait ServerApp: Send + Sync + 'static {
    type Domain: CommandSet;                     // implemented on a marker type of the SERVER crate

    const NAME: &'static str;                    // "tulip": binary tulip-server, tulip.db, problem urn:tulip:problem:*
    const ENV_PREFIX: &'static str;              // "TULIP": TULIP_DATA_DIR, TULIP_LISTEN, TULIP_BOOTSTRAP_TOKEN ...
    const TOKEN_PREFIX: &'static str;            // "tlp_": prefix of generated bearer tokens
    const TITLE: &'static str = "kit app";       // OpenAPI title
    const DESCRIPTION: &'static str = "Local-first app built on expressive-kit.";
    const DEFAULT_PORT: u16 = 3160;
    const WASM_CSP: bool = true;                 // allow 'wasm-unsafe-eval' in the CSP of the static web

    fn aliases() -> &'static [Alias] { &[] }
    fn mcp_resources() -> &'static [McpResource] { &[] }
    fn mcp_prompts() -> &'static [McpPrompt] { &[] }

    /// Server side reaction after ops were ingested (pushed by devices): return ops to mint (they are sealed when
    /// their class says so). Example: number an invoice when its `issue request` draft arrives.
    fn after_ingest(log: &OpLog<Self::Domain>, fresh: &[Op<Payload<Self>>], env: CtxEnv)
        -> Result<Vec<Op<Payload<Self>>>, CoreError> { Ok(Vec::new()) }

    fn validate_push_prefs(prefs: &Value) -> Result<Value, String> { Ok(prefs.clone()) }
    fn due_notifications(log: &OpLog<Self::Domain>, prefs: &Value, now: &LocalNow) -> Vec<Notification> { Vec::new() }
}
pub type Payload<D> = <<D as ServerApp>::Domain as Domain>::Payload;

pub struct Alias { pub verb: Verb, pub path: &'static str, pub command: &'static str,
                   pub id_field: Option<&'static str>, pub summary: &'static str }   // path like "/invoices/{id}"
pub enum Verb { Get, Post, Put, Patch, Delete }
pub struct McpResource { pub uri: &'static str, pub name: &'static str, pub description: &'static str, pub command: &'static str }
pub struct McpPrompt { pub name: &'static str, pub description: &'static str, pub text: &'static str }
pub struct Notification { pub id: String, pub kind: String, pub title: String, pub body: String, pub url: String }
pub struct LocalNow { pub now_ms: i64, pub date: String, pub minutes: i32 }   // in the server's time zone

// entry points
kit_server::cli::run::<MyApp>(embedded: Option<web::EmbeddedGet>) -> anyhow::Result<()>   // the whole main()
kit_server::build_router::<MyApp>(AppState<MyApp>) -> axum::Router                         // for tests
AppState::<MyApp>::open(config, clock) / open_with(config, clock, ids)                     // injectable clock and ids
```

`after_ingest` is the hook for "the server decides": the client pushes a draft (an `issue` request), the server mints the
sealed fact with the number. Notifications are computed from the log and a per device `prefs` JSON that the client
`PUT /api/v1/push/subscription` with `prefs`; delivery is once per (device, notification id).

Config (flag, then `<PREFIX>_<NAME>` environment, then default): `data-dir listen timezone web-dir backup-dir backup-keep
backup-hour no-backup cors-origins log-json bootstrap-token rate-per-second rate-burst max-ops max-push-ops-per-day
auth-fails-per-minute no-push push-contact push-tick-seconds push-allow-any-endpoint allowed-hosts public-https-url`.
`<PREFIX>_BOOTSTRAP_TOKEN` (32 characters or more) creates an admin token (stored hashed) at startup.

HTTP surface: `/healthz`, `/api/v1/meta` (includes `app`, `version`, `cursor`, `op_count`), `/api/v1/sync/{push,pull,events}`,
`/api/v1/commands/{name}`, `/api/v1/tokens`, `/api/v1/pair`, `/api/v1/pair/claim`, `/api/v1/admin/backup`,
`/api/v1/export`, `/api/v1/import`, `/api/v1/chain`, `/api/v1/push/*`, `/api/v1/openapi.json`, `/docs`, `/mcp`, static web.

## The store (kit-store), what Tulip may touch directly

```rust
Store::open(path) / Store::open_encrypted(path, key)        // SQLCipher build only (feature `sqlcipher`)
Store::append<P: OpPayload>(&self, ops: &[Op<P>]) -> Result<AppendResult>            // {accepted, duplicates, cursor}
Store::append_with(&self, ops, idem: impl FnOnce(&AppendResult) -> Option<IdempotencyEntry>) -> Result<AppendResult>
Store::ops_after::<P>(after: i64, limit: usize) -> Result<Vec<StoredOp<P>>>          // StoredOp { seq, op }
Store::backup_verified(dest) -> Result<BackupReport>        // VACUUM INTO + integrity_check + chain re-verification
Store::snapshot_put / snapshot_latest / snapshot_prune      // folded state cache for very large logs
Store::meta_get / meta_set / meta_get_or_init
```

Persisted format (`kit-store/src/migrations.rs`): table `ops(seq INTEGER PK AUTOINCREMENT, id UNIQUE, device, hlc, kind,
entity_id, payload, occurred_at, recorded_at, tz_offset_min, local_date, v, seal_seq, seal_prev, seal_hash, class,
seal_number, env_entity)`. `entity_id` is the entity the op declares (`Op::entity_id`) and, when the op declares none, the best effort guess
of `entity_of(payload)` (payload `id`, else the first `*_id` string, else `target`/`key`/`feature`), indexed alone and
with `kind`; `env_entity` is the declared envelope entity only. Seal columns: `seal_seq` (the only uniquely indexed one), `seal_prev`,
`seal_hash`. The schema is migrated with `rusqlite_migration`. Migrations 1 to 3 of the kit are, comment lines aside, identical to
the three migrations of `lilac-app/crates/lilac-store/src/migrations.rs` (checked with `diff`: the kit file only adds
migrations 4 to 8 after them), so a Lilac database at schema version 3 continues from migration 4. Opening a real Lilac
database file with the kit has not been run; see `LILAC-MIGRATION.md`.

## Web side

```ts
// @kit/engine-loader
Engine.init<CommandMap>({ module: () => import('tulip-wasm/tulip_wasm.js'), dbName?, store?, wasm?, now?, timeZone?,
                          deviceId?, rollover?, dayStartHour?: () => number }): Promise<Engine<CommandMap>>
engine.query(name, input?) / await engine.call(name, input?) / await engine.callDetailed(name, input?) -> {output, ops}
engine.subscribe(run)            // Svelte store contract
engine.today(): string           // civil day honouring dayStartHour()
engine.exportJson(format?) / await engine.importJson(text) / engine.verifyChain() / engine.localSummary({made, used})
new SyncClient(engine).configure({ baseUrl, token, initial?: 'pull' | 'merge' })
bindApp(app, { notify, undo?, undoLabel?, screenActive?, systemKinds? }) -> { live, act, undoOp, engine }
```

Types of the app's commands are generated: `npm run gen:types` runs `cargo run -p <domain> --example schemas --features
schemars` and writes `CommandMap` (name to `{scope, input, output}`).

## Things to decide in Tulip

1. Which facts are sealed (invoice number, issue date, period close) and which stay drafts (invoice lines before
   issue). Sealed ops are final: model corrections as reversing ops.
2. How a device asks for a sealed fact: a command run through REST/MCP (online) or a draft op plus `after_ingest`
   (works offline, the number arrives after sync). Both are supported; the second is the one that keeps the app local first.
3. The unit of `Scope`: kit has three. Tulip's roles map to scopes at token creation (`token create --scope`).
4. `needs_confirmation` on anything that sends something outside (emailing an invoice) or issues numbers.
5. Money: the kit has no money type. Use integer minor units plus a currency code in payloads.
6. SQLCipher: `kit-store` feature `sqlcipher` plus `Store::open_encrypted`; CI builds it, the dev host does not. Key
   handling is the app's (the kit never stores the key).
7. Multi-tenant: the kit is one database per app instance. Several businesses = several data dirs / instances.

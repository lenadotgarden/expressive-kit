---

## id: UPGRADING

Versioning and moving an app to a new kit version.

## Policy

- Tags are `kit-vX.Y.Z`. An app pins the submodule `vendor/kit` to a commit (normally a tag) and bumps it in one pull
  request that must pass the app's CI.
- 0.1.x is a patch line: no public API change, no wire or persisted format change.
- Anything that changes a wire format (op JSON, REST or sync shapes), a persisted format (SQLite schema, token hashing,
  snapshot format) or a public Rust or TypeScript signature gets a minor bump (0.2.0) and an entry below.
- Persisted formats change only with a migration. The kit's migrations are append-only `rusqlite_migration` steps
  (`kit-store/src/migrations.rs`); an app's own live in `ServerApp::store_migrations()` and run after the kit's. A
  migration that has shipped is never edited.
- A breaking change needs an ADR in `docs/adr/` of the kit (`0001` records the undo log decision).

## How to bump

1. `git -C vendor/kit fetch --tags && git -C vendor/kit checkout kit-vX.Y.Z`
2. Read the section of this file for every version you skip.
3. `cargo build`, `cargo test`, `npm run check`, then the app's end to end flow and its smoke test.
4. Commit the submodule pointer together with the code changes the notes asked for.

## 0.1.0 (first release)

Starting point: everything is new. What an app written against the pre-release commits has to know:

- `Op` has a field `entity_id: Option<Id>`. Struct literals of `Op` need `entity_id: None`. The field is omitted from
  the wire JSON when `None`, so ops of apps that do not use it hash and serialise as before.
- `CoreError` codes are open strings: `CoreError::new(code, message)`. A domain maps its own codes to HTTP statuses
  with `Domain::http_status(code)`; the server installs it at startup.
- Sealed kinds: `Domain::seal_policy()` and `Domain::class(payload)`. Nothing is sealed by default.
- Registry rows may carry builder modifiers after the confirmation flag: `prepares("commit_cmd")`,
  `consumes_confirmation()`, `commit()`, `external()`, `tier(..)`, `capability("c")`, `human_for_agents()`,
  `errors(&[..])`, `server_only()`, `entity_scoped()`, `mcp_hints(..)`. Without modifiers a command's tier follows its
  scope (`Read`, `Draft`, `Admin`).
- `CommandSet::effects_of(ctx)` returns the side effects a handler queued with `OpCtx::effect`; the server stores them
  in the `outbox` table in the same transaction as the ops.
- `AuthInfo` has `kind`, `can_commit`, `entities`, `capabilities`: build it with `AuthInfo::new(id, name, scope)` (a
  human who may commit) instead of a struct literal.
- `mcp::tools(app, Some(&auth))` returns the tools a caller may see; `None` returns every tool. `tools/list` over MCP
  is filtered by scope, capability and `can_commit`: a token with scope `write` no longer sees `admin` tools.
- `kit_server::cli::run::<App>(embedded)` still works. To use the new options build a `ServerBuilder::<App>` and call
  `.run().await`. `TierBudgets::default()` means no per tier limit.
- New routes: `GET /readyz` (open, like `/healthz`), `GET /metrics` (admin token), `GET /api/v1/chain`.
- New CLI flags of `token create`: `--kind`, `--can-commit`, `--entities`, `--capabilities`, `--expires-in-days`,
  `--ip-allow`.

### Persisted format changes (all by migration, in order)

| Migration (in order) | Adds                                                                                    |
| -------------------- | --------------------------------------------------------------------------------------- |
| 1                    | `ops`, `tokens`, `meta`, `idempotency`                                                  |
| 2, 3                 | `pairing_codes`; `push_subscriptions`, `push_sent`                                      |
| 4 seals              | `ops.seal_seq`, `ops.seal_prev`, `ops.seal_hash`, unique index on `seal_seq`            |
| 5 snapshots          | table `snapshots`                                                                       |
| 6 token model        | `tokens.kind`, `can_commit`, `entities`, `capabilities`, `expires_at`, `ip_allowlist`   |
| 7 envelope           | `ops.class`, `ops.seal_number`, `ops.env_entity`, index `(entity_id, kind)`             |
| 8                    | tables `confirmations`, `outbox`, `access_log` (append-only triggers); `snapshots.meta` |

Exact SQL: `crates/kit-store/src/migrations.rs`. Existing databases of the pre-release kit migrate in place on the next
open. A database written by Lilac itself has not been opened with the kit yet: do that on a copy first
(see `LILAC-MIGRATION.md`).

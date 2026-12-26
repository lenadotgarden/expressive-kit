---

## id: UPGRADING

Versioning and moving an app to a new kit version.

## Policy

- Tags are `kit-vX.Y.Z`. An app pins the submodule `vendor/kit` to a commit (normally a tag) and bumps it in one pull
  request that must pass the app's CI.
- 0.1.x is a patch line: no breaking public API change (trait items are added with defaults), no wire or persisted
  format change. A security fix may change behaviour: it is listed in the section of its version.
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

## 0.1.3 (pairing fix)

No wire, persisted format or signature change. Bump the pin; no code change is needed.

- Lilac has the same bug if it pulls 0.1.1 or 0.1.2: a link made with `<app> pair` on the server fails with
  "this pairing code is unknown, expired or already used" and the code is burned. Links made so far must be
  re-created after the bump.
- Operator codes (`created_by = 0`) now yield a human `write` token that may commit and has no entity limit.
- A claim that is refused (creator revoked, expired, agent, no commit right) leaves the code unused.
- New `Store::pairing_creator(sha256, now)` (read only). `claim_pairing_by` is unchanged.

## 0.1.2 (web)

No Rust, wire or persisted format change; no signature removed. Lilac and Fern: bump the pin, then

- Use `afterTransition(cb)` (from `@kit/engine-loader` or `@kit/ui`) for any work that a screen change starts and that
  can take more than a frame: do not run it in the `viewTransition` update callback.
- `live(...)` queries of a hidden tab are recomputed after the tab is shown again, not during the transition. Code that
  read a `live` value synchronously right after switching tab and expected it fresh must now wait one task (or call the
  engine directly). A screen must cope with an empty first value (`value === undefined`) on its first mount inside a
  transition; the empty state it already has for a loading engine is what shows.
- `NavigationRail` (collapsed): no API change; items, menu and action buttons are now centred on one axis. Check any
  app CSS that offset the menu button by hand and remove it.

## 0.1.1 (security release)

An app on 0.1.0 bumps the submodule with no code change unless one of these applies. Everything new in a trait has a
default; no persisted format and no op wire format changes (the migration list above is unchanged).

Behaviour changes (all security fixes; each one can bite a caller that relied on the old behaviour):

- **Pairing is human only.** `POST /api/v1/pair` answers 403 to an agent or integration token and to a human token
  without `can_commit`. The claimed token is `write` at most, keeps the creator's entity limit and is refused when the
  creator has been revoked or has expired. Lilac: its app token is a human token that may commit, so nothing changes
  for it; an agent that paired devices must stop.
- **`POST /api/v1/tokens` needs a human administrator** (an agent token with the admin scope no longer mints).
- **Default Host allow-list is loopback** (`127.0.0.1`, `localhost`, `[::1]`, any port). Before, an empty list allowed
  every Host. `serve` refuses to listen on a non-loopback address with an empty list. Set `<PREFIX>_ALLOWED_HOSTS` (Lilac
  already does on garden).
- **Failed-authentication limiter:** over the budget, a request with a valid token is served; the 429 now answers
  bad or missing tokens only.
- **Idempotency on confirm commands** compares the body the client sent. A client that replays a confirm with the same
  key and a different body now gets `idempotency_conflict`.
- **Text policy:** control characters (C0 except tab, newline and carriage return, DEL, C1, bidi overrides and isolates,
  line and paragraph separators, BOM) are refused in every command input (`bad_input`, 422). Strings are capped at
  100 000 characters unless the domain overrides `CommandSet::text_policy()`. Lilac: check that no note or journal text
  needs more; override the policy if it does.
- **`sync/pull`** returns only ops whose `entity_id` is in the token's entity list for a limited token (an unlimited
  token sees everything, as before). **`sync/push`** refuses, for a limited token, ops without or with another
  `entity_id`. Lilac never sets entity limits, so nothing changes for it.
- **MCP:** tool descriptions end with a data notice, `instructions` get `ServerApp::DATA_NOTICE` appended, results carry
  `_meta` (`untrusted`, `untrusted_paths`, `notice`). Prepare tools say to hand `approval_url` over.
- **Logging:** `rmcp`, `hyper`, `hyper_util` and `h2` are capped at `info`.

New items an app may use (all optional):

| Item | What it is for |
| ---- | -------------- |
| `CommandSet::entity_access`, `filter_output`, `text_policy`, `kit_registry::EntityAccess`, `kit_registry::text` | per call entity resolution, list filtering, text limits |
| `ServerApp::check_pushed_op` | which op kinds a given token may push (tier per kind) |
| `ServerApp::PAIRED_TOKEN_TTL_MS`, `COMMIT_GRANT_TTL_MS` | token lifetimes (default: paired tokens never expire, grants 5 min) |
| `ServerApp::UNTRUSTED_KEYS`, `DATA_NOTICE` | what the MCP surface marks as outside data |
| `POST /api/v1/commit-grant`, `GET /api/v1/devices`, `DELETE /api/v1/devices/{id}` | step-up commits and sign-out from the app |
| `Meta.at_rest`, `/readyz` `at_rest` | `plaintext` or `sqlcipher` |
| `restore --min-generation --min-chain --mac-key-file --allow-rollback --revoke-tokens`, config `backup-mac-key-file` | backup rollback, truncation and forgery checks |
| `kit_server::cli::restore_with`, `RestoreOpts` | the same from code (`restore` keeps its signature) |

Migration notes for Lilac (when it moves to this kit): keep `PAIRED_TOKEN_TTL_MS` at `None` to keep paired devices
as they are, or set 30 days like Tulip and add a re-pair prompt to the app; nothing else is required.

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

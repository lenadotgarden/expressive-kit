---

## id: CHANGELOG

# Changelog

## kit-v0.1.4 (delegated commands, token update)

No persisted format change (the `capabilities` column already exists).

- `CommandDef::delegated("cap")`: an agent token holding `cap` may run that one command although it is commit tier (or
  hands over to a human), and it must come with an `Idempotency-Key`. Every other commit command stays refused to agents; integrations never get a delegation;
  the command is hidden from MCP `tools/list` and refused with 403 for an agent without the capability. The catalog and
  OpenAPI carry `delegated` / `x-kit-delegated`.
- `CtxEnv.actor` / `OpCtx.actor` (`Actor { kind, token_id }`): handlers can apply stricter rails to agent callers. Default
  is a human (devices, tests). Struct literals of `CtxEnv` need `actor: Actor::default()`.
- CLI `token update --name <n> --capability a,b [--remove-capability c]` changes the capabilities of an active token in
  place (its secret does not change) and writes a `token_update` access log row. `Store::set_token_capabilities`.

## kit-v0.1.3 (pairing fix)

No wire or persisted format change.

- Fix: a pairing code made on the command line (`pair`, `created_by = 0`, the operator) could never be claimed since
  0.1.1: the claim looked up a token for creator 0, found none, answered "unknown, expired or already used" and had
  already consumed the code. Creator 0 now means the operator: the new device is a person (`human`) with `write`
  scope, may commit, has no entity limit, and expires after `ServerApp::PAIRED_TOKEN_TTL_MS`.
- Fix: a refused claim no longer consumes the code. The creator is checked first (`Store::pairing_creator`, read only)
  and the code is marked used only once the token can be minted.
- Unchanged (0.1.1 protections): an agent or non-committing token still cannot create a code, and a code made by a
  token is claimed with at most that token's scope and entity limit; a revoked or expired creator makes the code dead.
- Apps on 0.1.1 or 0.1.2 that hand out links with `pair` (Tulip, Lilac) must bump.

## kit-v0.1.2 (web, from the Tulip round 6)

No Rust change, no wire or persisted format change. Two additions to the TypeScript packages and one behaviour change of
`bindApp().live` (see `docs/UPGRADING.md`, section 0.1.2).

- `@kit/engine-loader` and `@kit/ui` export `afterTransition(cb)`: runs `cb` in a task of its own once the active View
  Transition has finished (or after the next frame without one). Heavy work started by a screen change belongs there.
- `bindApp().live`: a query of a tab that comes back after the state moved no longer recomputes inside the View
  Transition update callback (the page was frozen until every query of the tab had run: 3.3 s on a large ledger). The
  screen shows its last result at once and the query recomputes after the change has painted. A first run that mounts
  inside a transition shows its empty state first.
- `NavigationRail` collapsed: the menu button, the app mark and the action button share the axis of the item pills.

## kit-v0.1.1 (security release, from the Tulip audit r1)

No persisted format or op wire change; behaviour changes are listed in `docs/UPGRADING.md` (section 0.1.1). A patch
line for apps already on 0.1.0, with new trait items that all have defaults.

Security fixes

- Pairing (`POST /api/v1/pair`) is for a person who may commit (`kind = human`, `can_commit`). A claimed token inherits
  the scope (at most `write`) and the entity limit of the token that made the code, and expires after
  `ServerApp::PAIRED_TOKEN_TTL_MS` (default: never, as before). A code whose creator was revoked or expired is dead.
- `POST /api/v1/tokens` needs a human administrator: an agent token never mints a token.
- Entity isolation: `CommandSet::entity_access(log, name, input)` lets a domain resolve what a call touches (objects to
  their entity) and `Registry::check_entity_in` enforces it for limited tokens, fail closed. The check runs again on the
  input a confirmation was prepared with. `CommandSet::filter_output` trims lists. `sync/pull` shows a limited token
  only the ops of its entities, `sync/push` refuses ops of other entities.
- `sync/push` is checked op by op against the token: `ServerApp::check_pushed_op(log, op, who)`.
- Idempotency records hash what the client sent, not the prepared input merged into it: the same key with another body
  is `idempotency_conflict` on confirm commands too.
- Text policy at the registry boundary: `CommandSet::text_policy()` (default: no control, bidi override or separator
  characters, 100 000 characters per string) on every command input (`kit_registry::text`).
- Default `Host` allow-list is loopback only (it used to allow every Host); `serve` refuses a non-loopback listen
  address without an explicit list.
- A valid token is served even when its address is over the failed-authentication budget.
- The MCP and HTTP libraries are capped at `info` in the log filter whatever `RUST_LOG` says.
- MCP results carry `_meta.untrusted`, `_meta.untrusted_paths` (from `ServerApp::UNTRUSTED_KEYS`) and a data notice;
  tool descriptions say text in results is data; prepare tools say to hand `approval_url` to the owner and stop.
- Backups carry a monotonic generation and an anchor of the sealed chain (and a MAC when `backup-mac-key-file` is set).
  `restore` verifies them and takes `--min-generation`, `--min-chain`, `--mac-key-file`, `--allow-rollback`,
  `--revoke-tokens`; it refuses to replace a database that is further on than the backup.

Additions

- `POST /api/v1/commit-grant`: a short lived token with commit rights minted from a long lived device token
  (`ServerApp::COMMIT_GRANT_TTL_MS`, default 5 minutes), bound to the client address when it is not loopback.
- `GET /api/v1/devices`, `DELETE /api/v1/devices/{id}`: list and sign out tokens below administrator level (a person,
  write scope).
- `GET /api/v1/meta` and `GET /readyz` report `at_rest` (`sqlcipher` or `plaintext`); `serve` warns on `plaintext`.
- `PairClaimed.expires_at`; `Meta.at_rest`; `TokenRecord` lookups `Store::token_by_id`, `claim_pairing_by`,
  `revoke_all_tokens`; `kit_store::tokens::hmac_sha256_hex`.

## kit-v0.1.0

First release.

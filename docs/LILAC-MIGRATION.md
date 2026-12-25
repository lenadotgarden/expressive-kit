---

## id: LILAC-MIGRATION

What Lilac changes to consume the kit (phase B of the Tulip plan). Written from the kit side: every statement below was
checked in the code of the kit or by diffing against `lilac-app`; what was not checked is listed at the end.

## Acceptance (from the Tulip architecture, section 4.5)

Core test count (174 plus the ignored perf bench), the 47 command smoke, `docs/openapi.json` byte identical except
generator metadata, WASM gzip within 1 percent of 280 KB, all Playwright e2e, one iOS install. Wire formats, API paths,
ids, op kinds and on-disk data do not change. Any failure reverts the pull request.

## Steps

1. Add the submodule at `vendor/kit`, exclude it from the root workspace (`exclude = ["vendor/kit"]`), add
   `vendor/kit/packages/*` to the npm workspaces, extend the kit's Biome, tsconfig and deny bases.
2. Rust: depend on `kit-hlc`, `kit-oplog`, `kit-registry`, `kit-store`, `kit-server`, `kit-wasm-bindings` by path and
   delete the copies in `lilac-core`, `lilac-store` and `lilac-server` as each one is replaced.
3. `impl Domain for Lilac`: `NAME`, `Payload`, `State`, `apply`; `seal_policy()` and `class()` keep their defaults
   (nothing sealed). Add `http_status(code)` only if Lilac has codes the kit does not know.
4. `Op` literals need `entity_id: None`. With `None` the wire JSON and the hash input are unchanged (the field is
   skipped when absent).
5. `impl ServerApp for LilacApp`: `NAME = "lilac"`, `ENV_PREFIX = "LILAC"`, `TOKEN_PREFIX` as today. Keep
   `SEALED_REJECT_CODE = "sealed_forbidden"` (the default). Problem documents keep `urn:lilac:problem:` because
   `PROBLEM_URN_PREFIX` is empty and the prefix follows `NAME`. The aliases, MCP resources and prompts, push
   preferences, `due_notifications` and `after_ingest` (achievement grants) move over unchanged.
6. Commands keep their table rows. New in the kit and optional: tiers and `server_only` (default tier follows the
   scope), `prepares` and `consumes_confirmation`, `capability`, side effects.
7. Web: rename imports `@lilac/ui` to `@kit/ui` with the codemod, keep `packages/lilac-ui` for the habit specific
   components, use `@kit/engine-loader` and `@kit/router`. Delete the duplicated workflows in favour of the reusable
   ones in `.github/workflows/`.

## Differences visible to a Lilac user or test

- MCP `tools/list` is now filtered per caller: scope, capability and `can_commit`. Lilac's tokens are human tokens that
  may commit, but a `read` token no longer lists `write` tools. Lilac's own MCP tests that count tools with a token of
  a lower scope than `admin` must count with an `admin` token (the counter example's smoke test had the same change).
- Two routes are new: `GET /readyz` and `GET /metrics` (admin). They appear in the OpenAPI document, so Lilac's
  `docs/openapi.json` gains two paths: this is a diff of the acceptance criterion above and must be reviewed, not
  regenerated blindly.
- `Executed` (the REST response of a command) is `{output, ops_applied, cursor}`, defined in
  `kit-server/src/app.rs`; the counter integration tests read it that way.
- The server now runs the scheduler: jobs `reconcile`, `housekeeping`, `outbox`, `backup_soon`, `backup_nightly`,
  `snapshot` (the last only for domains with snapshots). Lilac's own reconciler and nightly backup tasks are replaced by
  them; a Lilac job (push notifications scheduler) stays where it is until moved to `ServerBuilder::job`.

## Database

The kit's migrations 1 to 3 match Lilac's three migrations (diff of the two `migrations.rs` files, comments aside), and
the kit adds migrations 4 to 8 after them: seal columns, snapshots, token model, envelope columns, confirmations,
outbox and access log. Lilac's tokens table gains columns with defaults that preserve today's behaviour (`kind =
'human'`, `can_commit = 1`, no entity limit, no expiry, no address list).

## Not verified (do these first, on a copy)

- Opening a real Lilac database file with the kit and replaying it. Only the migration text was compared.
- That `docs/openapi.json` of Lilac stays identical apart from the two new paths: the kit's generator was written from
  Lilac's but has not been run against Lilac's domain.
- The 174 test count, WASM size and iOS install: they need Lilac itself.
- Entity indexing: both stores fall back to `entity_of(payload)` when an op declares no entity (`kit-store/src/store.rs`,
  `lilac-store/src/store.rs`) but the two functions DIFFER: Lilac checks a fixed list (`id`, `habit_id`, `event_id`,
  `counter_id`, `target`, `pause_id`, `log_id`, `achievement_id`, `key`, `feature`), the kit takes `id`, else the first
  `*_id` string in key order, else `target`/`key`/`feature`. For payloads with several `*_id` fields the indexed entity
  can change. If a Lilac query depends on the column, set `Op::entity_id` explicitly in the domain.

---

## id: ADR-0001

# Validate a write through an undo log, not a clone of the state

Status: accepted (kit 0.1.0).

## Context

Lilac validated a write by cloning the whole folded state, applying the ops to the clone and keeping the clone on
success. The cost grows with the size of the state: 275 ms per write at 50k ops was measured in Lilac. Tulip needs a
write at 100k postings inside 150 ms p95.

## Decision

`OpLog::speculate` and `OpLog::checkpoint` / `rollback` apply ops in place and record inverse steps (`kit-oplog/src/undo.rs`).
A failed batch is rolled back step by step; a successful one drops the checkpoint. The server takes a checkpoint, applies
the batch, writes it in one SQLite transaction and rolls back in memory if the database refuses it.

## Measured

`cargo test --release -p kit-oplog --test undo_log bench -- --ignored --nocapture` on the dev host (aarch64), one extra
op validated against a log of N ops of the test domain (a map of 20 items; the state is small, so the clone numbers are a
lower bound for real domains):

| ops     | clone, median of 15 | undo log, median of 15 |
| ------- | ------------------- | ---------------------- |
| 10 000  | 0.994 ms            | 0.004 ms               |
| 50 000  | 8.701 ms            | 0.005 ms               |
| 100 000 | 20.287 ms           | 0.007 ms               |

The Lilac figure (275 ms at 50k) was measured on Lilac's real state, which this benchmark does not reproduce.

## Consequences

The gain exists only for domains that override `Domain::apply_undoable` and record just what the fold touched
(`LwwMap::register` / `restore`). The default implementation is correct for every domain but clones the whole state
once per op, so a domain that keeps the default pays the old cost. The benchmark domain overrides it; the counter
example keeps the default. Tulip must override it. Rollback behaviour is covered by the tests in
`crates/kit-oplog/tests/undo_log.rs`.

//! Integration tests: the axum router driven in-process over a temp SQLite database.
//! One test binary (disk is tight); suites live in `suites/`.

#![allow(
    clippy::pedantic,
    clippy::needless_borrows_for_generic_args,
    clippy::bool_assert_comparison,
    clippy::len_zero
)]

mod common;

#[path = "suites/capabilities.rs"]
mod capabilities;
#[path = "suites/pairing.rs"]
mod pairing;
#[path = "suites/perf.rs"]
mod perf;
#[path = "suites/push.rs"]
mod push;
#[path = "suites/rest_mcp.rs"]
mod rest_mcp;
#[path = "suites/security.rs"]
mod security;
#[path = "suites/sync.rs"]
mod sync;

//! # kit-registry
//!
//! The single command table of an app. REST routes, the OpenAPI document, MCP tools and the WASM
//! binding surface are all generated from it: one entry per command, never a second place where a
//! rule is implemented.
//!
//! A command is `(name, scope, input type, output type, handler)` plus flags for agents:
//!
//! * [`Scope`]: `read < write < admin`, enforced by [`Registry::dispatch_checked`];
//! * [`Idempotency`]: whether a retry is naturally safe or an `Idempotency-Key` is recommended/required;
//! * `needs_confirmation`: the caller must pass [`ExecOpts::confirmed`] (REST header `X-Confirm: true`,
//!   MCP argument `confirm`), otherwise [`CoreError::ConfirmationRequired`] (HTTP 428);
//! * a description written for an LLM and a JSON example.
//!
//! Handlers have the pure signature `(&OpLog<D>, &Ctx, Input) -> Result<(Vec<Op>, Output)>`: they
//! never mutate state, the caller persists and applies the returned ops. Time, ids and the device are
//! injected through [`OpCtx`] (embed it in your own `Ctx`), so tests are deterministic.
//!
//! [`engine::Engine`] is the platform independent JSON engine behind the WASM bindings
//! (`kit-wasm-bindings`); [`catalog::Catalog`] feeds the server's OpenAPI and MCP generators.

#![allow(clippy::needless_pass_by_value, clippy::type_complexity)]

pub mod catalog;
pub mod ctx;
pub mod engine;
pub mod model;
pub mod registry;
pub mod text;

pub use catalog::{Catalog, CommandMeta, normalize_schema, schema_document};
pub use ctx::{Actor, CtxEnv, OpCtx};
pub use registry::{
    Caller, CallerKind, CommandDef, CommandOutcome, CommandSet, Confirm, EntityAccess, ExecOpts,
    Idempotency, McpHints, Registry, Scope, SideEffect, Tier, schema_of,
};

pub use kit_oplog::{CoreError, Result};

#[doc(hidden)]
pub use kit_oplog::OpLog as __OpLog;
#[doc(hidden)]
pub use serde_json;

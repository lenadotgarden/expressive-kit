//! # counter-domain
//!
//! The toy domain of the expressive-kit example: named counters you increment, with undo, a confirmed
//! delete and server-sealed "period closes". It exists to prove the whole chain (domain crate, server,
//! WASM engine, web app, REST + MCP) and to show an app how little code a domain needs:
//!
//! * [`CounterOp`] is the typed op payload ([`kit_oplog::op_kinds!`]);
//! * [`CounterState`] and [`Counter::apply`](kit_oplog::Domain::apply) fold ops, order-insensitively;
//! * [`commands`] is the command table (REST routes, OpenAPI, MCP tools and the WASM surface come from it);
//! * `period.close` is a **sealed** op: only the server may append it, it is hash chained and immutable.
//!
//! No IO, no clock, no randomness: callers inject time, ids and device through [`Ctx`].

pub mod commands;
pub mod ops;
pub mod state;

pub use commands::{COMMANDS, Ctx};
pub use ops::CounterOp;
pub use state::{CounterState, view};

use kit_hlc::Id;
use kit_oplog::{Domain, Op, OpClass, OpLog, Result};
use kit_registry::{CommandDef, CommandSet, OpCtx};

/// The domain marker type. Implements [`Domain`] and [`CommandSet`].
pub struct Counter;

impl Domain for Counter {
    type Payload = CounterOp;
    type State = CounterState;

    fn apply(state: &mut CounterState, op: &Op<CounterOp>) -> Result<()> {
        state.apply(op);
        Ok(())
    }

    fn class(p: &CounterOp) -> OpClass {
        match p {
            CounterOp::PeriodClose(_) => OpClass::Sealed,
            _ => OpClass::Draft,
        }
    }

    fn tombstone_target(p: &CounterOp) -> Option<Id> {
        match p {
            CounterOp::Void(v) => Some(v.target),
            _ => None,
        }
    }
}

impl CommandSet for Counter {
    type Ctx = Ctx;

    fn commands() -> &'static [CommandDef<Counter, Ctx>] {
        COMMANDS
    }

    fn make_ctx(_log: &OpLog<Counter>, base: OpCtx) -> Ctx {
        Ctx::new(base)
    }

    fn effects_of(ctx: &Ctx) -> Vec<kit_registry::SideEffect> {
        ctx.take_effects()
    }
}

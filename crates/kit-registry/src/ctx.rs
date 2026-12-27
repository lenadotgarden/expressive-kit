//! The injected environment of one command call.

use crate::registry::CallerKind;
use crate::registry::SideEffect;
use kit_hlc::{CivilDate, Hlc, HlcClock, Id, UtcMs};
use kit_oplog::{OP_VERSION, Op, OpPayload};
use std::cell::{Cell, RefCell};

/// Raw inputs of a call, supplied by the host (server, WASM caller, test). JSON shape of the WASM
/// `ctx_json`: `{now, tz_offset_min, device, id_base}`.
#[derive(Debug, Clone, Copy, serde::Deserialize)]
pub struct CtxEnv {
    /// Who is calling (server calls only; devices and tests leave the default, a human).
    #[serde(default)]
    pub actor: Actor,
    /// Current instant, milliseconds since the Unix epoch.
    pub now: UtcMs,
    /// UTC offset of the device in minutes at `now`.
    pub tz_offset_min: i16,
    /// Writing device.
    pub device: Id,
    /// Fresh random id (UUIDv7 recommended) per call; sub ids derive from it.
    pub id_base: Id,
}

/// The principal of one call, for handlers that must treat agent callers more strictly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
pub struct Actor {
    /// Kind of principal.
    pub kind: CallerKind,
    /// Row id of the token (0 for a device or a test).
    pub token_id: i64,
}

impl Default for Actor {
    fn default() -> Self {
        Actor {
            kind: CallerKind::Human,
            token_id: 0,
        }
    }
}

/// Time, ids and HLC for the ops of one command call. Not `Sync` (interior counters). Embed it in the
/// app's `Ctx` next to whatever else handlers need (the app's notion of "today", settings, ...).
#[derive(Debug)]
pub struct OpCtx {
    /// Current instant.
    pub now: UtcMs,
    /// UTC offset in minutes.
    pub tz_offset_min: i16,
    /// Device writing the ops.
    pub device: Id,
    /// Who is calling.
    pub actor: Actor,
    id_base: Id,
    id_n: Cell<u32>,
    clock: Cell<HlcClock>,
    effects: RefCell<Vec<SideEffect>>,
}

impl OpCtx {
    /// Build a context; the HLC resumes after `max_hlc` (the highest timestamp the log has seen).
    pub fn new(env: CtxEnv, max_hlc: Hlc) -> Self {
        OpCtx {
            now: env.now,
            tz_offset_min: env.tz_offset_min,
            device: env.device,
            actor: env.actor,
            id_base: env.id_base,
            id_n: Cell::new(0),
            clock: Cell::new(HlcClock::resume(env.device, max_hlc)),
            effects: RefCell::new(Vec::new()),
        }
    }

    /// Queue a request for the outside world; the server runs it after the command's transaction commits
    /// (outbox with retry). Dropped when the handler fails. See [`SideEffect`].
    pub fn effect(&self, effect: SideEffect) {
        self.effects.borrow_mut().push(effect);
    }

    /// Drain the queued effects (what `CommandSet::effects_of` returns).
    pub fn take_effects(&self) -> Vec<SideEffect> {
        std::mem::take(&mut *self.effects.borrow_mut())
    }

    /// A fresh id (derived from the injected base, so no randomness here).
    pub fn new_id(&self) -> Id {
        let n = self.id_n.get() + 1;
        self.id_n.set(n);
        Id::derive(self.id_base, n)
    }

    /// The next HLC (strictly greater than everything seen so far).
    pub fn tick(&self) -> Hlc {
        let mut c = self.clock.get();
        let h = c.tick(u64::try_from(self.now.max(0)).unwrap_or(0));
        self.clock.set(c);
        h
    }

    /// An op about something that happens now, on `local_date`.
    pub fn op<P: OpPayload>(&self, local_date: CivilDate, kind: P) -> Op<P> {
        self.op_at(self.now, local_date, kind)
    }

    /// An op with an explicit occurrence instant and local date (backfill).
    pub fn op_at<P: OpPayload>(&self, occurred_at: UtcMs, local_date: CivilDate, kind: P) -> Op<P> {
        Op {
            id: self.new_id(),
            device: self.device,
            hlc: self.tick(),
            recorded_at: self.now,
            occurred_at,
            tz_offset_min: self.tz_offset_min,
            local_date,
            kind,
            v: OP_VERSION,
            seal: None,
            entity_id: None,
        }
    }
}

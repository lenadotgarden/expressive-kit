//! Platform independent JSON engine: the folded [`OpLog`] plus JSON in/out helpers. The WASM layer
//! (`kit-wasm-bindings`) only adapts these types for JavaScript; everything here is plain Rust and
//! covered by host tests.

use crate::ctx::CtxEnv;
use crate::registry::{CommandSet, Registry};
use kit_hlc::Id;
use kit_oplog::{Applied, CoreError, Domain, Op, OpLog, OpPayload, Origin, verify_chain};
use serde::Deserialize;
use serde_json::{Value, json};

/// Failure with a stable machine code (the [`CoreError`] codes plus `bad_json`).
#[derive(Debug, Clone, PartialEq)]
pub struct ApiError {
    /// Stable code (`bad_input`, `not_found`, ...).
    pub code: &'static str,
    /// Human readable message (English).
    pub message: String,
}

impl ApiError {
    fn bad_json(what: &str, e: &serde_json::Error) -> Self {
        Self {
            code: "bad_json",
            message: format!("{what}: {e}"),
        }
    }
    /// JSON text `{"code":..,"message":..}` used as the JS error message.
    pub fn to_json(&self) -> String {
        json!({"code": self.code, "message": self.message}).to_string()
    }
}

impl From<CoreError> for ApiError {
    fn from(e: CoreError) -> Self {
        Self {
            code: e.code(),
            message: e.to_string(),
        }
    }
}

/// A command to run in [`Engine::snapshot_queries`].
#[derive(Debug, Deserialize)]
pub struct QueryIn {
    /// Command name (read scope).
    pub name: String,
    /// Command input (default `{}`).
    #[serde(default = "empty_object")]
    pub input: Value,
}

fn empty_object() -> Value {
    json!({})
}

/// The folded state of one replica plus command dispatch, all in JSON.
pub struct Engine<D: CommandSet> {
    log: OpLog<D>,
}

impl<D: CommandSet> Default for Engine<D> {
    fn default() -> Self {
        Self::new()
    }
}

impl<D: CommandSet> Engine<D> {
    /// An empty engine.
    pub fn new() -> Self {
        Engine { log: OpLog::new() }
    }

    /// The underlying log (host tests, custom queries).
    pub fn log(&self) -> &OpLog<D> {
        &self.log
    }

    /// Fold a JSON array of ops as a replica (what was pulled from the server or loaded from local
    /// storage). One bad op does not stop the batch. Returns
    /// `{applied: [id], duplicates: [id], errors: [{index,id,code,message}]}`.
    pub fn apply_ops(&mut self, ops_json: &str) -> Result<String, ApiError> {
        let items: Vec<Value> =
            serde_json::from_str(ops_json).map_err(|e| ApiError::bad_json("ops", &e))?;
        let (mut applied, mut duplicates, mut errors) = (Vec::new(), Vec::new(), Vec::new());
        for (index, v) in items.into_iter().enumerate() {
            let id = v.get("id").cloned().unwrap_or(Value::Null);
            let res = serde_json::from_value::<Op<D::Payload>>(v)
                .map_err(|e| ApiError {
                    code: "invalid_op",
                    message: e.to_string(),
                })
                .and_then(|op| self.log.apply(op, Origin::Replica).map_err(ApiError::from));
            match res {
                Ok(Applied::New) => applied.push(id),
                Ok(Applied::Duplicate) => duplicates.push(id),
                Err(e) => {
                    errors.push(
                        json!({"index": index, "id": id, "code": e.code, "message": e.message}),
                    );
                }
            }
        }
        Ok(json!({"applied": applied, "duplicates": duplicates, "errors": errors}).to_string())
    }

    fn ctx(&self, ctx_json: &str) -> Result<D::Ctx, ApiError> {
        let env: CtxEnv =
            serde_json::from_str(ctx_json).map_err(|e| ApiError::bad_json("ctx", &e))?;
        Ok(D::ctx_from_env(&self.log, env))
    }

    /// Run a command without changing the state. Returns `{ops: [Op], output: ..}`. The caller
    /// persists `ops` and then calls [`Engine::apply_ops`]. WASM callers are the user's own device:
    /// they hold the scope of the user (admin), the flags `needs_confirmation` and key requirements
    /// are the UI's business.
    pub fn dispatch(
        &self,
        name: &str,
        input_json: &str,
        ctx_json: &str,
    ) -> Result<String, ApiError> {
        let input: Value = if input_json.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(input_json).map_err(|e| ApiError::bad_json("input", &e))?
        };
        let ctx = self.ctx(ctx_json)?;
        let out = Registry::<D>::dispatch(&self.log, &ctx, name, input)?;
        let ops: Vec<Value> = out.ops.iter().map(|o| json!(o)).collect();
        let mut v = json!({"ops": ops, "output": out.output});
        if !out.effects.is_empty() {
            v["effects"] = json!(out.effects);
        }
        serde_json::to_string(&v).map_err(|e| ApiError::bad_json("output", &e))
    }

    /// [`Engine::dispatch`] as the **device** surface (what the wasm exports call): commands that need the
    /// server (prepare, commit and external tiers, and anything flagged `server_only`) are answered
    /// `needs_server` instead of producing ops the device cannot make valid (an unsealed preview of a sealed
    /// fact would fail to apply with `chain_broken`).
    pub fn dispatch_client(
        &self,
        name: &str,
        input_json: &str,
        ctx_json: &str,
    ) -> Result<String, ApiError> {
        if let Some(def) = Registry::<D>::get(name)
            && def.needs_server()
        {
            return Err(ApiError {
                code: "needs_server",
                message: format!("`{name}` runs on the server only; try again online"),
            });
        }
        self.dispatch(name, input_json, ctx_json)
    }

    /// Fold ONE op (JSON) as a replica: `{status: "new" | "duplicate"}`, or an error with the core code.
    pub fn apply(&mut self, op_json: &str) -> Result<String, ApiError> {
        let v: Value = serde_json::from_str(op_json).map_err(|e| ApiError::bad_json("op", &e))?;
        let op = serde_json::from_value::<Op<D::Payload>>(v).map_err(|e| ApiError {
            code: "invalid_op",
            message: e.to_string(),
        })?;
        let status = match self.log.apply(op, Origin::Replica)? {
            Applied::New => "new",
            Applied::Duplicate => "duplicate",
        };
        Ok(json!({ "status": status }).to_string())
    }

    /// The domain's derived views in one JSON document (`CommandSet::derive`).
    pub fn derive(&self, ctx_json: &str) -> Result<String, ApiError> {
        let ctx = self.ctx(ctx_json)?;
        serde_json::to_string(&D::derive(&self.log, &ctx))
            .map_err(|e| ApiError::bad_json("derived", &e))
    }

    /// Verify the sealed chain of a JSON array of ops without loading them anywhere (a device checking what it
    /// is about to fold): `{ok: true, len, head}` or `{ok: false, error}`.
    pub fn verify_ops(ops_json: &str) -> String {
        let parsed: Result<Vec<Op<D::Payload>>, _> = serde_json::from_str(ops_json);
        match parsed {
            Ok(ops) => match verify_chain(ops.iter()) {
                Ok(r) => json!({"ok": true, "len": r.len, "head": r.head.hash}).to_string(),
                Err(e) => json!({"ok": false, "error": e.to_string()}).to_string(),
            },
            Err(e) => json!({"ok": false, "error": format!("ops: {e}")}).to_string(),
        }
    }

    /// [`Engine::dispatch`] and fold the resulting ops into the state at once (non persistent callers).
    pub fn dispatch_apply(
        &mut self,
        name: &str,
        input_json: &str,
        ctx_json: &str,
    ) -> Result<String, ApiError> {
        let text = self.dispatch_client(name, input_json, ctx_json)?;
        let v: Value =
            serde_json::from_str(&text).map_err(|e| ApiError::bad_json("outcome", &e))?;
        let ops = v.get("ops").cloned().unwrap_or_else(|| json!([]));
        self.apply_ops(&ops.to_string())?;
        Ok(text)
    }

    /// Run several read commands against one consistent state and clock.
    /// Input `[{name, input?}]`, output `[output]` in the same order (write commands are refused).
    pub fn snapshot_queries(&self, queries_json: &str, ctx_json: &str) -> Result<String, ApiError> {
        let qs: Vec<QueryIn> =
            serde_json::from_str(queries_json).map_err(|e| ApiError::bad_json("queries", &e))?;
        let ctx = self.ctx(ctx_json)?;
        let mut outs = Vec::with_capacity(qs.len());
        for q in qs {
            let def = Registry::<D>::get(&q.name)
                .ok_or_else(|| CoreError::UnknownCommand(q.name.clone()))?;
            if def.is_mutation() {
                return Err(CoreError::Forbidden {
                    command: q.name,
                    required: def.scope.as_str().to_owned(),
                }
                .into());
            }
            outs.push(Registry::<D>::dispatch(&self.log, &ctx, &q.name, q.input)?.output);
        }
        serde_json::to_string(&outs).map_err(|e| ApiError::bad_json("output", &e))
    }

    /// Every op ordered by HLC, as a JSON array.
    pub fn export_ops(&self) -> String {
        serde_json::to_string(&self.log.ops_by_hlc()).unwrap_or_else(|_| "[]".into())
    }

    /// Number of ops folded in.
    pub fn op_count(&self) -> usize {
        self.log.op_count()
    }

    /// Highest HLC seen, text form.
    pub fn max_hlc(&self) -> String {
        self.log.max_hlc().to_string()
    }

    /// Whether an op id is known.
    pub fn has_op(&self, id: &str) -> bool {
        id.parse::<Id>().is_ok_and(|i| self.log.op(&i).is_some())
    }

    /// Verify the sealed hash chain of everything folded in:
    /// `{ok: true, len, head}` or `{ok: false, error}`.
    pub fn verify_chain(&self) -> String {
        match verify_chain(self.log.ops()) {
            Ok(r) => json!({"ok": true, "len": r.len, "head": r.head.hash}).to_string(),
            Err(e) => json!({"ok": false, "error": e.to_string()}).to_string(),
        }
    }
}

/// The command registry as JSON: `[{name, scope, description, example, mutation, idempotency,
/// needs_confirmation}]`.
pub fn registry_json<D: CommandSet>() -> String {
    Registry::<D>::to_json().to_string()
}

/// Kind names a payload type knows are not discoverable generically; apps expose `KNOWN` themselves.
#[allow(dead_code)]
fn _payload_bound<D: Domain>(p: &D::Payload) -> &str {
    p.kind()
}

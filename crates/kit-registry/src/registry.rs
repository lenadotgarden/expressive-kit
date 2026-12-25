//! Command definitions, the registry facade and the `commands!` table macro.

use crate::ctx::{CtxEnv, OpCtx};
use kit_oplog::{CoreError, Domain, Op, OpLog, Result};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// Access level required by a command. `Read < Write < Admin`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Queries only.
    Read,
    /// Records facts and edits definitions.
    Write,
    /// Import, bulk operations, anything an agent should not do by default.
    Admin,
}

impl Scope {
    /// Wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Read => "read",
            Scope::Write => "write",
            Scope::Admin => "admin",
        }
    }

    /// Parse `read|write|admin`.
    pub fn parse(s: &str) -> Option<Scope> {
        match s {
            "read" => Some(Scope::Read),
            "write" => Some(Scope::Write),
            "admin" => Some(Scope::Admin),
            _ => None,
        }
    }
}

/// How safe it is to repeat a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Idempotency {
    /// Repeating the call has no further effect (queries, set-style writes): no key needed.
    Natural,
    /// Appends new facts on every call: clients should send an `Idempotency-Key` so retries are safe.
    KeyRecommended,
    /// Like [`Idempotency::KeyRecommended`] but the server refuses calls without a key.
    KeyRequired,
}

impl Idempotency {
    /// Wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Idempotency::Natural => "natural",
            Idempotency::KeyRecommended => "key_recommended",
            Idempotency::KeyRequired => "key_required",
        }
    }
}

/// What a command produced: ops to persist plus its JSON output.
pub struct CommandOutcome<D: Domain> {
    /// Ops to append (already ordered; apply with [`OpLog::apply`]).
    pub ops: Vec<Op<D::Payload>>,
    /// Output matching the command's output type.
    pub output: Value,
}

impl<D: Domain> Clone for CommandOutcome<D> {
    fn clone(&self) -> Self {
        CommandOutcome {
            ops: self.ops.clone(),
            output: self.output.clone(),
        }
    }
}

impl<D: Domain> std::fmt::Debug for CommandOutcome<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandOutcome")
            .field("ops", &self.ops)
            .field("output", &self.output)
            .finish()
    }
}

impl<D: Domain> PartialEq for CommandOutcome<D> {
    fn eq(&self, other: &Self) -> bool {
        self.ops == other.ops && self.output == other.output
    }
}

/// Per-call execution options chosen by the transport.
#[derive(Debug, Clone, Copy, Default)]
pub struct ExecOpts {
    /// The caller explicitly confirmed a `needs_confirmation` command.
    pub confirmed: bool,
    /// An idempotency key accompanies the call.
    pub has_idempotency_key: bool,
}

/// A domain that exposes a command table. Implemented by the same marker type as [`Domain`].
pub trait CommandSet: Domain {
    /// The app's command context (embeds [`OpCtx`]).
    type Ctx;
    /// The command table.
    fn commands() -> &'static [CommandDef<Self, Self::Ctx>];
    /// Build the context of one call. `log` is the state the command will see.
    fn make_ctx(log: &OpLog<Self>, base: OpCtx) -> Self::Ctx;

    /// Convenience: [`CommandSet::make_ctx`] from raw host inputs.
    fn ctx_from_env(log: &OpLog<Self>, env: CtxEnv) -> Self::Ctx {
        Self::make_ctx(log, OpCtx::new(env, log.max_hlc()))
    }
}

type Handler<D, C> = fn(&OpLog<D>, &C, Value) -> Result<CommandOutcome<D>>;

/// One entry of the registry.
pub struct CommandDef<D: Domain, C> {
    /// Stable `snake_case` name.
    pub name: &'static str,
    /// Required scope.
    pub scope: Scope,
    /// Description written for an LLM agent.
    pub description: &'static str,
    /// Example input as JSON text.
    pub example: &'static str,
    /// Retry safety.
    pub idempotency: Idempotency,
    /// The caller must confirm explicitly (destructive or irreversible commands).
    pub needs_confirmation: bool,
    handler: Handler<D, C>,
    input_schema: fn() -> Value,
    output_schema: fn() -> Value,
}

impl<D: Domain, C> Clone for CommandDef<D, C> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<D: Domain, C> Copy for CommandDef<D, C> {}

impl<D: Domain, C> std::fmt::Debug for CommandDef<D, C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CommandDef({}, {})", self.name, self.scope.as_str())
    }
}

impl<D: Domain, C> CommandDef<D, C> {
    /// Build an entry by hand (prefer [`commands!`](crate::commands)).
    #[allow(clippy::too_many_arguments)]
    pub const fn new(
        name: &'static str,
        scope: Scope,
        description: &'static str,
        example: &'static str,
        idempotency: Idempotency,
        needs_confirmation: bool,
        handler: Handler<D, C>,
        input_schema: fn() -> Value,
        output_schema: fn() -> Value,
    ) -> Self {
        CommandDef {
            name,
            scope,
            description,
            example,
            idempotency,
            needs_confirmation,
            handler,
            input_schema,
            output_schema,
        }
    }

    /// JSON Schema of the input (`null` unless the `schemars` feature is on).
    pub fn input_schema(&self) -> Value {
        (self.input_schema)()
    }
    /// JSON Schema of the output (`null` unless the `schemars` feature is on).
    pub fn output_schema(&self) -> Value {
        (self.output_schema)()
    }
    /// Whether the command may produce ops.
    pub fn is_mutation(&self) -> bool {
        self.scope != Scope::Read
    }
}

/// JSON Schema of `T` (`null` unless the `schemars` feature is on). Used by [`commands!`](crate::commands).
#[cfg(feature = "schemars")]
pub fn schema_of<T: schemars::JsonSchema>() -> Value {
    serde_json::to_value(schemars::schema_for!(T)).unwrap_or(Value::Null)
}
/// JSON Schema of `T` (`null` unless the `schemars` feature is on). Used by [`commands!`](crate::commands).
#[cfg(not(feature = "schemars"))]
#[allow(clippy::extra_unused_type_parameters)]
pub fn schema_of<T>() -> Value {
    Value::Null
}

/// Typed handler signature used by [`commands!`](crate::commands).
pub type Typed<D, C, I, O> =
    fn(&OpLog<D>, &C, I) -> Result<(Vec<Op<<D as Domain>::Payload>>, O)>;

/// Decode the input (`null` becomes `{}`), run the typed handler, encode the output.
pub fn run<D: Domain, C, I: DeserializeOwned, O: Serialize>(
    log: &OpLog<D>,
    ctx: &C,
    v: Value,
    f: Typed<D, C, I, O>,
) -> Result<CommandOutcome<D>> {
    let v = if v.is_null() { json!({}) } else { v };
    let input: I = serde_json::from_value(v).map_err(|e| CoreError::BadInput(e.to_string()))?;
    let (ops, out) = f(log, ctx, input)?;
    let output = serde_json::to_value(out).map_err(|e| CoreError::Internal(e.to_string()))?;
    Ok(CommandOutcome { ops, output })
}

/// Declares the command table of an app.
///
/// ```ignore
/// kit_registry::commands! {
///     pub static COMMANDS: [Counter, Ctx] = {
///         counter_incr, Write, IncrIn, IncrOut, handlers::incr,
///             "Add `by` (default 1) to a counter.", r#"{"counter_id":"<id>"}"#, KeyRecommended, false;
///         counter_get, Read, GetIn, GetOut, handlers::get, "Read a counter.", "{}", Natural, false;
///     }
/// }
/// ```
#[macro_export]
macro_rules! commands {
    ($vis:vis static $table:ident : [$dom:ty, $ctx:ty] = {
        $($name:ident, $scope:ident, $in:ty, $out:ty, $handler:path, $doc:literal, $example:literal, $idem:ident, $confirm:literal;)*
    }) => {
        /// Every registered command, in documentation order.
        $vis static $table: &[$crate::CommandDef<$dom, $ctx>] = &[$($crate::CommandDef::new(
            stringify!($name),
            $crate::Scope::$scope,
            $doc,
            $example,
            $crate::Idempotency::$idem,
            $confirm,
            {
                fn h(
                    l: &$crate::__OpLog<$dom>,
                    c: &$ctx,
                    v: $crate::serde_json::Value,
                ) -> $crate::Result<$crate::CommandOutcome<$dom>> {
                    $crate::registry::run::<$dom, $ctx, $in, $out>(l, c, v, $handler)
                }
                h
            },
            $crate::schema_of::<$in>,
            $crate::schema_of::<$out>,
        ),)*];
    };
}

/// The registry facade over the app's command table.
pub struct Registry<D: CommandSet>(std::marker::PhantomData<D>);

impl<D: CommandSet> Registry<D> {
    /// All commands.
    pub fn commands() -> &'static [CommandDef<D, D::Ctx>] {
        D::commands()
    }

    /// Look up a command by name.
    pub fn get(name: &str) -> Option<&'static CommandDef<D, D::Ctx>> {
        D::commands().iter().find(|c| c.name == name)
    }

    /// Run a command: parse `input`, run the handler, return ops and output. No scope check.
    pub fn dispatch(
        log: &OpLog<D>,
        ctx: &D::Ctx,
        name: &str,
        input: Value,
    ) -> Result<CommandOutcome<D>> {
        let def = Self::get(name).ok_or_else(|| CoreError::UnknownCommand(name.to_owned()))?;
        (def.handler)(log, ctx, input)
    }

    /// [`Registry::dispatch`] after the checks every transport shares: the caller's `granted` scope,
    /// the confirmation flag and the idempotency-key requirement.
    pub fn dispatch_checked(
        log: &OpLog<D>,
        ctx: &D::Ctx,
        granted: Scope,
        opts: ExecOpts,
        name: &str,
        input: Value,
    ) -> Result<CommandOutcome<D>> {
        let def = Self::get(name).ok_or_else(|| CoreError::UnknownCommand(name.to_owned()))?;
        Self::check(def, granted, opts)?;
        (def.handler)(log, ctx, input)
    }

    /// The pre-flight checks of [`Registry::dispatch_checked`] on their own (the server runs them
    /// before it takes the write lock).
    pub fn check(def: &CommandDef<D, D::Ctx>, granted: Scope, opts: ExecOpts) -> Result<()> {
        if granted < def.scope {
            return Err(CoreError::Forbidden {
                command: def.name.to_owned(),
                required: def.scope.as_str().to_owned(),
            });
        }
        if def.needs_confirmation && !opts.confirmed {
            return Err(CoreError::ConfirmationRequired(def.name.to_owned()));
        }
        if def.idempotency == Idempotency::KeyRequired && !opts.has_idempotency_key {
            return Err(CoreError::IdempotencyKeyRequired(def.name.to_owned()));
        }
        Ok(())
    }

    /// The table as JSON `[{name, scope, description, example, mutation, idempotency, needs_confirmation}]`.
    pub fn to_json() -> Value {
        Value::Array(
            Self::commands()
                .iter()
                .map(|c| {
                    json!({
                        "name": c.name,
                        "scope": c.scope.as_str(),
                        "description": c.description,
                        "example": serde_json::from_str::<Value>(c.example).unwrap_or(Value::Null),
                        "mutation": c.is_mutation(),
                        "idempotency": c.idempotency.as_str(),
                        "needs_confirmation": c.needs_confirmation,
                    })
                })
                .collect(),
        )
    }
}

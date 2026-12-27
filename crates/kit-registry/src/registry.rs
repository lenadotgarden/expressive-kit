//! Command definitions, the registry facade and the `commands!` table macro.

use crate::ctx::{CtxEnv, OpCtx};
use kit_oplog::{CoreError, Domain, Op, OpLog, Result};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// Access level required by a command. `Read < Write < Admin`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, serde::Deserialize,
)]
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

/// The kind of a command in the two-phase protocol of apps that issue irreversible facts. Orthogonal to
/// [`Scope`] (what a token may do): a tier says what the command is.
///
/// * `Read`: queries.
/// * `Draft`: edits reversible data (documents in draft, categorisations, settings).
/// * `Prepare`: computes a preview of an irreversible action and stores a confirmation; changes nothing.
/// * `Commit`: performs the irreversible action (appends sealed ops). Needs [`Caller::can_commit`].
/// * `Admin`: configuration, tokens, exports.
/// * `External`: talks to the outside world (through an outbox side effect).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// Queries only.
    Read,
    /// Reversible edits.
    Draft,
    /// Preview of an irreversible action.
    Prepare,
    /// The irreversible action.
    Commit,
    /// Configuration and bulk operations.
    Admin,
    /// Side effects on other systems.
    External,
}

impl Tier {
    /// Wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Read => "read",
            Tier::Draft => "draft",
            Tier::Prepare => "prepare",
            Tier::Commit => "commit",
            Tier::Admin => "admin",
            Tier::External => "external",
        }
    }

    /// The tier a command gets when it does not declare one: from its scope.
    pub const fn default_for(scope: Scope) -> Tier {
        match scope {
            Scope::Read => Tier::Read,
            Scope::Write => Tier::Draft,
            Scope::Admin => Tier::Admin,
        }
    }
}

/// Who must agree before the command runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confirm {
    /// No extra agreement beyond the scope and tier checks.
    None,
    /// An agent token without `can_commit` is answered `needs_confirmation`: a human has to do it (or approve it).
    HumanForAgents,
}

/// What kind of principal is calling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallerKind {
    /// A person in the app (session or paired device token).
    Human,
    /// An LLM agent or script acting for the user.
    Agent,
    /// Another system calling a narrow entry point (webhook, sibling app).
    Integration,
}

impl CallerKind {
    /// Wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            CallerKind::Human => "human",
            CallerKind::Agent => "agent",
            CallerKind::Integration => "integration",
        }
    }

    /// Parse `human|agent|integration`.
    pub fn parse(s: &str) -> Option<CallerKind> {
        match s {
            "human" => Some(CallerKind::Human),
            "agent" => Some(CallerKind::Agent),
            "integration" => Some(CallerKind::Integration),
            _ => None,
        }
    }
}

/// Which entities a call touches, as resolved by the domain from the command and its input (see
/// [`CommandSet::entity_access`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntityAccess {
    /// The call touches no entity (global data): any caller may make it.
    Unscoped,
    /// The call touches exactly these entities; a caller limited to some entities needs all of them.
    Entities(Vec<kit_hlc::Id>),
    /// The domain cannot tell which entity the call touches: a limited caller is refused (fail closed).
    Unresolved,
}

/// The authenticated caller as the registry sees it (built from a token by the server).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    /// Kind of principal.
    pub kind: CallerKind,
    /// Granted scope.
    pub scope: Scope,
    /// May run `Commit` tier commands.
    pub can_commit: bool,
    /// Entities the caller is limited to (empty = all).
    pub entities: Vec<kit_hlc::Id>,
    /// Integration capabilities granted (for example `events:write`).
    pub capabilities: Vec<String>,
    /// Per call options chosen by the transport.
    pub opts: ExecOpts,
}

impl Caller {
    /// A person with `scope` who may commit (the default of the single user apps and of tests).
    pub fn human(scope: Scope) -> Self {
        Caller {
            kind: CallerKind::Human,
            scope,
            can_commit: true,
            entities: Vec::new(),
            capabilities: Vec::new(),
            opts: ExecOpts::default(),
        }
    }

    /// The same caller with per call options.
    pub fn with_opts(mut self, opts: ExecOpts) -> Self {
        self.opts = opts;
        self
    }
}

/// How the MCP annotations of a tool are derived. `None` = derive from the tier.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct McpHints {
    /// `readOnlyHint`.
    pub read_only: Option<bool>,
    /// `idempotentHint`.
    pub idempotent: Option<bool>,
    /// `destructiveHint`.
    pub destructive: Option<bool>,
}

/// A request for the outside world, produced by a command and executed by the server **after** the
/// transaction that stored its ops, through an outbox (retry, backoff, idempotency). Serialisable so it can wait in
/// a table; the key makes enqueueing and execution idempotent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct SideEffect {
    /// What to do, an app defined name (`upload_document`, `calendar_put`).
    pub kind: String,
    /// Idempotency key: at most one outbox row per key, and the key is handed to the executor so the remote side
    /// can deduplicate too.
    pub key: String,
    /// Arguments, opaque to the kit.
    pub payload: Value,
}

impl SideEffect {
    /// Build an effect.
    pub fn new(kind: impl Into<String>, key: impl Into<String>, payload: Value) -> Self {
        SideEffect {
            kind: kind.into(),
            key: key.into(),
            payload,
        }
    }
}

/// What a command produced: ops to persist, its JSON output and the requests for the outside world.
pub struct CommandOutcome<D: Domain> {
    /// Ops to append (already ordered; apply with [`OpLog::apply`]).
    pub ops: Vec<Op<D::Payload>>,
    /// Output matching the command's output type.
    pub output: Value,
    /// Side effects to run after the transaction commits (see [`SideEffect`]).
    pub effects: Vec<SideEffect>,
}

impl<D: Domain> Clone for CommandOutcome<D> {
    fn clone(&self) -> Self {
        CommandOutcome {
            ops: self.ops.clone(),
            output: self.output.clone(),
            effects: self.effects.clone(),
        }
    }
}

impl<D: Domain> std::fmt::Debug for CommandOutcome<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandOutcome")
            .field("ops", &self.ops)
            .field("output", &self.output)
            .field("effects", &self.effects)
            .finish()
    }
}

impl<D: Domain> PartialEq for CommandOutcome<D> {
    fn eq(&self, other: &Self) -> bool {
        self.ops == other.ops && self.output == other.output && self.effects == other.effects
    }
}

/// Per-call execution options chosen by the transport.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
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

    /// Side effects the handlers queued in `ctx` during one call (drain them: `OpCtx::take_effects`). Default: none.
    /// The registry calls it after every handler and keeps the result only when the handler succeeded.
    fn effects_of(_ctx: &Self::Ctx) -> Vec<SideEffect> {
        Vec::new()
    }

    /// The derived views the web app wants in one call (the wasm `derive()` export). Default: `null`.
    fn derive(_log: &OpLog<Self>, _ctx: &Self::Ctx) -> Value {
        Value::Null
    }

    /// Which entities the call `name` with `input` touches. Only consulted for a caller limited to some entities.
    /// The default keeps the historical rule (an `entity_scoped` command names its entity in `entity_id`, every other
    /// command is global); a domain with several entities overrides it and resolves ids of objects to their entity,
    /// answering [`EntityAccess::Unresolved`] when it cannot.
    fn entity_access(_log: &OpLog<Self>, name: &str, input: &Value) -> EntityAccess {
        let scoped = Self::commands()
            .iter()
            .any(|c| c.name == name && c.entity_scoped);
        if !scoped {
            return EntityAccess::Unscoped;
        }
        match input
            .get("entity_id")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<kit_hlc::Id>().ok())
        {
            Some(id) => EntityAccess::Entities(vec![id]),
            None => EntityAccess::Unresolved,
        }
    }

    /// Remove from the output of `name` what a caller limited to `allowed` entities may not see (lists that span
    /// entities). Default: nothing.
    fn filter_output(_name: &str, _allowed: &[kit_hlc::Id], _output: &mut Value) {}

    /// Limits on the text of command inputs. Default: control characters refused, 100 000 characters per string.
    fn text_policy() -> crate::text::TextPolicy {
        crate::text::TextPolicy::default()
    }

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
    /// What the command is in the prepare/commit protocol (default: from the scope).
    pub tier: Tier,
    /// Capability an integration or agent token must hold to call it (`events:write`).
    pub capability: Option<&'static str>,
    /// An agent token holding `capability` may run this command although its tier is `Commit` (or it hands over to
    /// a human): a narrow delegation chosen per command. A human still runs it as before, every other commit tier
    /// command stays refused to agents.
    pub delegated: bool,
    /// Whether an agent without commit rights has to hand over to a human.
    pub confirm: Confirm,
    /// Error codes the command can return besides the generic ones (documented in OpenAPI and MCP).
    pub errors: &'static [&'static str],
    /// MCP annotation overrides.
    pub mcp: McpHints,
    /// Cannot run on a device: the browser surface answers `needs_server`. Implied by the prepare, commit and
    /// external tiers.
    pub server_only: bool,
    /// The input carries an `entity_id` and a caller limited to some entities may only use its own.
    pub entity_scoped: bool,
    /// For a `Prepare` command: the name of the commit command that consumes its confirmation.
    pub prepares: Option<&'static str>,
    /// For a `Commit` command: the server consumes the confirmation named by `confirmation_id` first (single use,
    /// ten minutes, bound to the prepared input) and runs the command on the prepared input.
    pub consumes_confirmation: bool,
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
            tier: Tier::default_for(scope),
            capability: None,
            delegated: false,
            confirm: Confirm::None,
            errors: &[],
            mcp: McpHints {
                read_only: None,
                idempotent: None,
                destructive: None,
            },
            server_only: false,
            entity_scoped: false,
            prepares: None,
            consumes_confirmation: false,
            handler,
            input_schema,
            output_schema,
        }
    }

    /// Declare the tier explicitly.
    pub const fn tier(mut self, tier: Tier) -> Self {
        self.tier = tier;
        self
    }
    /// A `Prepare` command whose confirmation is consumed by `commit_command`.
    pub const fn prepares(mut self, commit_command: &'static str) -> Self {
        self.tier = Tier::Prepare;
        self.prepares = Some(commit_command);
        self
    }
    /// A `Commit` command (needs `can_commit`).
    pub const fn commit(mut self) -> Self {
        self.tier = Tier::Commit;
        self
    }
    /// A `Commit` command that consumes a stored confirmation (see [`CommandDef::consumes_confirmation`]).
    pub const fn consumes_confirmation(mut self) -> Self {
        self.tier = Tier::Commit;
        self.consumes_confirmation = true;
        self
    }
    /// An `External` command.
    pub const fn external(mut self) -> Self {
        self.tier = Tier::External;
        self
    }
    /// Require a capability.
    pub const fn capability(mut self, capability: &'static str) -> Self {
        self.capability = Some(capability);
        self
    }
    /// Delegate this command (commit tier or hand over) to agent tokens holding `capability`; refused to agents
    /// without it. The command must still carry its own safety rails (plan hash, caps) for agent callers.
    pub const fn delegated(mut self, capability: &'static str) -> Self {
        self.capability = Some(capability);
        self.delegated = true;
        self
    }
    /// An agent without commit rights must hand over to a human.
    pub const fn human_for_agents(mut self) -> Self {
        self.confirm = Confirm::HumanForAgents;
        self
    }
    /// List the error codes the command may return.
    pub const fn errors(mut self, errors: &'static [&'static str]) -> Self {
        self.errors = errors;
        self
    }
    /// Override the MCP annotations.
    pub const fn mcp_hints(mut self, hints: McpHints) -> Self {
        self.mcp = hints;
        self
    }
    /// Mark the command as not runnable on a device.
    pub const fn server_only(mut self) -> Self {
        self.server_only = true;
        self
    }
    /// Restrict callers limited to some entities to their own (input field `entity_id`).
    pub const fn entity_scoped(mut self) -> Self {
        self.entity_scoped = true;
        self
    }

    /// Whether a device must refuse to run it itself (`server_only`, or a prepare, commit or external tier).
    pub const fn needs_server(&self) -> bool {
        self.server_only || matches!(self.tier, Tier::Prepare | Tier::Commit | Tier::External)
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
pub type Typed<D, C, I, O> = fn(&OpLog<D>, &C, I) -> Result<(Vec<Op<<D as Domain>::Payload>>, O)>;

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
    Ok(CommandOutcome {
        ops,
        output,
        effects: Vec::new(),
    })
}

/// Declares the command table of an app. After the confirmation flag a row may list builder modifiers
/// (`prepares("x_confirm")`, `consumes_confirmation()`, `commit()`, `external()`, `tier(..)`, `capability("c")`,
/// `human_for_agents()`, `errors(&[..])`, `server_only()`, `entity_scoped()`, `mcp_hints(..)`), see [`CommandDef`].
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
    ($(#[$m:meta])* $vis:vis static $table:ident : [$dom:ty, $ctx:ty] = {
        $($name:ident, $scope:ident, $in:ty, $out:ty, $handler:path, $doc:literal, $example:literal, $idem:ident, $confirm:literal $(, $modifier:ident ( $($marg:expr),* $(,)? ))* ;)*
    }) => {
        $(#[$m])*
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
        )$(.$modifier($($marg),*))*,)*];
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

    /// Run a command: parse `input`, run the handler, return ops, output and side effects. No scope check.
    pub fn dispatch(
        log: &OpLog<D>,
        ctx: &D::Ctx,
        name: &str,
        input: Value,
    ) -> Result<CommandOutcome<D>> {
        let def = Self::get(name).ok_or_else(|| CoreError::UnknownCommand(name.to_owned()))?;
        Self::run_def(def, log, ctx, input)
    }

    fn run_def(
        def: &CommandDef<D, D::Ctx>,
        log: &OpLog<D>,
        ctx: &D::Ctx,
        input: Value,
    ) -> Result<CommandOutcome<D>> {
        if let Err(p) = crate::text::check_value(&input, &D::text_policy()) {
            return Err(CoreError::BadInput(format!("text refused at {p}")));
        }
        let res = (def.handler)(log, ctx, input);
        // always drain: effects queued by a handler that then failed must not leak into the next call
        let effects = D::effects_of(ctx);
        let mut out = res?;
        out.effects = effects;
        Ok(out)
    }

    /// [`Registry::dispatch`] after the checks every transport shares: the caller's `granted` scope,
    /// the confirmation flag and the idempotency-key requirement. (A human who may commit.)
    pub fn dispatch_checked(
        log: &OpLog<D>,
        ctx: &D::Ctx,
        granted: Scope,
        opts: ExecOpts,
        name: &str,
        input: Value,
    ) -> Result<CommandOutcome<D>> {
        Self::dispatch_scoped(
            log,
            ctx,
            name,
            input,
            &Caller::human(granted).with_opts(opts),
        )
    }

    /// The whole policy for one call: scope, tier (`Commit` needs `can_commit`), capability, confirmation policy,
    /// entity scope, the legacy confirmation flag and idempotency key requirement, then the handler.
    pub fn dispatch_scoped(
        log: &OpLog<D>,
        ctx: &D::Ctx,
        name: &str,
        input: Value,
        caller: &Caller,
    ) -> Result<CommandOutcome<D>> {
        let def = Self::get(name).ok_or_else(|| CoreError::UnknownCommand(name.to_owned()))?;
        Self::check_caller(def, caller)?;
        Self::check_entity_in(log, def, caller, &input)?;
        Self::run_def(def, log, ctx, input)
    }

    /// The input independent half of the policy of [`Registry::dispatch_scoped`] (the server runs it before it takes
    /// the write lock).
    pub fn check_caller(def: &CommandDef<D, D::Ctx>, caller: &Caller) -> Result<()> {
        let forbidden = |required: &str| CoreError::Forbidden {
            command: def.name.to_owned(),
            required: required.to_owned(),
        };
        if caller.scope < def.scope {
            return Err(forbidden(def.scope.as_str()));
        }
        match (caller.kind, def.capability) {
            (CallerKind::Human, _) | (CallerKind::Agent, None) => {}
            (_, Some(cap)) => {
                if !caller.capabilities.iter().any(|c| c == cap) {
                    return Err(forbidden(&format!("capability {cap}")));
                }
            }
            (CallerKind::Integration, None) => {
                // an integration may call the entry points of its capabilities and nothing else
                return Err(forbidden("a capability of the integration token"));
            }
        }
        let delegate = def.delegated && Self::holds_delegation(def, caller);
        if delegate && !caller.opts.has_idempotency_key {
            // a delegated commit is retried by an agent: it always names its attempt
            return Err(CoreError::IdempotencyKeyRequired(def.name.to_owned()));
        }
        if def.tier == Tier::Commit && !caller.can_commit && !delegate {
            return Err(CoreError::new(
                "needs_confirmation",
                format!(
                    "`{}` commits an irreversible change: a person with commit rights must run or approve it",
                    def.name
                ),
            ));
        }
        if def.confirm == Confirm::HumanForAgents
            && caller.kind == CallerKind::Agent
            && !caller.can_commit
            && !delegate
        {
            return Err(CoreError::new(
                "needs_confirmation",
                format!("`{}` needs a person to confirm it", def.name),
            ));
        }
        if def.needs_confirmation && !caller.opts.confirmed {
            return Err(CoreError::ConfirmationRequired(def.name.to_owned()));
        }
        if def.idempotency == Idempotency::KeyRequired && !caller.opts.has_idempotency_key {
            return Err(CoreError::IdempotencyKeyRequired(def.name.to_owned()));
        }
        Ok(())
    }

    /// Whether an agent caller holds the capability a delegated command names.
    pub fn holds_delegation(def: &CommandDef<D, D::Ctx>, caller: &Caller) -> bool {
        caller.kind == CallerKind::Agent
            && def
                .capability
                .is_some_and(|c| caller.capabilities.iter().any(|x| x == c))
    }

    /// Entity scope: a caller limited to some entities may only call an `entity_scoped` command for them.
    /// Fails closed when the input names no entity.
    pub fn check_entity(def: &CommandDef<D, D::Ctx>, caller: &Caller, input: &Value) -> Result<()> {
        if !def.entity_scoped || caller.entities.is_empty() {
            return Ok(());
        }
        let ok = input
            .get("entity_id")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<kit_hlc::Id>().ok())
            .is_some_and(|id| caller.entities.contains(&id));
        if ok {
            Ok(())
        } else {
            Err(CoreError::Forbidden {
                command: def.name.to_owned(),
                required: "an entity the token is allowed to use".to_owned(),
            })
        }
    }

    /// Entity scope with the domain's resolution ([`CommandSet::entity_access`]): a caller limited to some entities may
    /// only make calls that touch those entities, and a call whose entity cannot be resolved is refused.
    pub fn check_entity_in(
        log: &OpLog<D>,
        def: &CommandDef<D, D::Ctx>,
        caller: &Caller,
        input: &Value,
    ) -> Result<()> {
        if caller.entities.is_empty() {
            return Ok(());
        }
        let denied = || CoreError::Forbidden {
            command: def.name.to_owned(),
            required: "an entity the token is allowed to use".to_owned(),
        };
        match D::entity_access(log, def.name, input) {
            EntityAccess::Unscoped => Ok(()),
            EntityAccess::Entities(v)
                if !v.is_empty() && v.iter().all(|e| caller.entities.contains(e)) =>
            {
                Ok(())
            }
            EntityAccess::Entities(_) | EntityAccess::Unresolved => Err(denied()),
        }
    }

    /// Whether the command should be listed for the caller (MCP `tools/list`): commit tier commands are hidden from
    /// callers without `can_commit`, and an integration sees only the commands of its capabilities.
    pub fn visible(def: &CommandDef<D, D::Ctx>, caller: &Caller) -> bool {
        if def.tier == Tier::Commit
            && !caller.can_commit
            && !(def.delegated && Self::holds_delegation(def, caller))
        {
            return false;
        }
        match caller.kind {
            CallerKind::Human => true,
            CallerKind::Agent => def
                .capability
                .is_none_or(|c| caller.capabilities.iter().any(|x| x == c)),
            CallerKind::Integration => def
                .capability
                .is_some_and(|c| caller.capabilities.iter().any(|x| x == c)),
        }
    }

    /// The legacy pre-flight checks (scope, confirmation flag, key) for a human with `granted` scope.
    pub fn check(def: &CommandDef<D, D::Ctx>, granted: Scope, opts: ExecOpts) -> Result<()> {
        Self::check_caller(def, &Caller::human(granted).with_opts(opts))
    }

    /// The table as JSON `[{name, scope, description, example, mutation, idempotency, needs_confirmation}]`.
    pub fn to_json() -> Value {
        Value::Array(
            Self::commands()
                .iter()
                .map(|c| {
                    let mut v = json!({
                        "name": c.name,
                        "scope": c.scope.as_str(),
                        "description": c.description,
                        "example": serde_json::from_str::<Value>(c.example).unwrap_or(Value::Null),
                        "mutation": c.is_mutation(),
                        "idempotency": c.idempotency.as_str(),
                        "needs_confirmation": c.needs_confirmation,
                        "tier": c.tier.as_str(),
                        "server_only": c.needs_server(),
                    });
                    if c.delegated {
                        v["delegated"] = json!(true);
                    }
                    if let Some(cap) = c.capability {
                        v["capability"] = json!(cap);
                    }
                    v
                })
                .collect(),
        )
    }
}

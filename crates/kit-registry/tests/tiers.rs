#![allow(clippy::unnecessary_wraps)]
//! K5 and K7 of the Tulip expectations: tiers, capabilities, confirmation policy, entity scope, caller
//! checks, side effects and the `server_only` flag, on a toy domain with a prepare/commit pair.

use kit_hlc::{CivilDate, Id};
use kit_oplog::{CoreError, Domain, Op, OpLog, Result, op_kinds};
use kit_registry::{
    Caller, CallerKind, Catalog, CommandSet, Confirm, ExecOpts, OpCtx, Registry, Scope, SideEffect,
    Tier, commands, engine::Engine,
};
use serde_json::json;

kit_registry::model! {
    struct Entry { id: Id, entity_id: Id, text: String }
    struct AddIn { entity_id: Id, text: String }
    struct Empty {}
    struct Out { ok: bool }
    struct ConfirmIn { confirmation_id: String }
}
op_kinds! {
    /// Toy.
    enum T { "entry.add" => Add(Entry) }
}

#[derive(Default, Clone)]
struct S {
    n: usize,
}
struct App;
impl Domain for App {
    type Payload = T;
    type State = S;
    fn apply(s: &mut S, _op: &Op<T>) -> Result<()> {
        s.n += 1;
        Ok(())
    }
}

struct Ctx {
    base: OpCtx,
}

fn add(_l: &OpLog<App>, c: &Ctx, i: AddIn) -> Result<(Vec<Op<T>>, Out)> {
    let id = c.base.new_id();
    let op = c.base.op(
        CivilDate::from_epoch_days(20_000),
        T::Add(Entry {
            id,
            entity_id: i.entity_id,
            text: i.text.clone(),
        }),
    );
    c.base.effect(SideEffect::new(
        "notify",
        format!("added-{id}"),
        json!({"text": i.text}),
    ));
    Ok((vec![op], Out { ok: true }))
}

fn nothing(_l: &OpLog<App>, _c: &Ctx, _i: Empty) -> Result<(Vec<Op<T>>, Out)> {
    Ok((vec![], Out { ok: true }))
}

fn fails(_l: &OpLog<App>, c: &Ctx, _i: Empty) -> Result<(Vec<Op<T>>, Out)> {
    c.base.effect(SideEffect::new("never", "k", json!({})));
    Err(CoreError::new("period_closed", "closed"))
}

fn confirm(_l: &OpLog<App>, _c: &Ctx, _i: ConfirmIn) -> Result<(Vec<Op<T>>, Out)> {
    Ok((vec![], Out { ok: true }))
}

commands! {
    /// Toy table exercising every tier.
    pub static COMMANDS: [App, Ctx] = {
        entry_list, Read, Empty, Out, nothing, "List.", "{}", Natural, false;
        entry_add, Write, AddIn, Out, add, "Add an entry.", r#"{"entity_id":"x","text":"t"}"#, KeyRecommended, false, entity_scoped(), errors(&["period_closed"]);
        entry_issue_prepare, Write, Empty, Out, nothing, "Prepare.", "{}", Natural, false, prepares("entry_issue_confirm");
        entry_issue_confirm, Write, ConfirmIn, Out, confirm, "Commit.", r#"{"confirmation_id":"c"}"#, KeyRequired, false, consumes_confirmation(), server_only();
        entry_ingest, Write, Empty, Out, nothing, "Integration entry point.", "{}", Natural, false, capability("events:write");
        entry_settle, Write, Empty, Out, nothing, "Needs a human when an agent asks.", "{}", Natural, false, human_for_agents();
        entry_classify, Write, Empty, Out, nothing, "Commit tier, delegated to agents holding classify.", "{}", Natural, false, commit(), delegated("classify");
        entry_fail, Write, Empty, Out, fails, "Fails.", "{}", Natural, false;
        entry_send, Write, Empty, Out, nothing, "Talks to the outside.", "{}", Natural, false, external();
        entry_purge, Admin, Empty, Out, nothing, "Admin.", "{}", Natural, false;
    }
}
impl CommandSet for App {
    type Ctx = Ctx;
    fn commands() -> &'static [kit_registry::CommandDef<App, Ctx>] {
        COMMANDS
    }
    fn make_ctx(_l: &OpLog<App>, base: OpCtx) -> Ctx {
        Ctx { base }
    }
    fn effects_of(c: &Ctx) -> Vec<SideEffect> {
        c.base.take_effects()
    }
}

fn env() -> kit_registry::CtxEnv {
    kit_registry::CtxEnv {
        now: 1_700_000_000_000,
        tz_offset_min: 0,
        device: Id::from_u128(0xd),
        id_base: Id::from_u128(0x77),
        actor: kit_registry::Actor::default(),
    }
}

fn caller(kind: CallerKind, scope: Scope, can_commit: bool) -> Caller {
    Caller {
        kind,
        scope,
        can_commit,
        entities: vec![],
        capabilities: vec![],
        opts: ExecOpts {
            confirmed: false,
            has_idempotency_key: true,
        },
    }
}

fn run(
    name: &str,
    input: serde_json::Value,
    c: &Caller,
) -> Result<kit_registry::CommandOutcome<App>> {
    let log = OpLog::<App>::new();
    let ctx = App::ctx_from_env(&log, env());
    Registry::<App>::dispatch_scoped(&log, &ctx, name, input, c)
}

#[test]
fn tiers_default_from_the_scope_and_can_be_overridden() {
    let tier = |n: &str| Registry::<App>::get(n).unwrap().tier;
    assert_eq!(tier("entry_list"), Tier::Read);
    assert_eq!(tier("entry_add"), Tier::Draft);
    assert_eq!(tier("entry_purge"), Tier::Admin);
    assert_eq!(tier("entry_issue_prepare"), Tier::Prepare);
    assert_eq!(tier("entry_issue_confirm"), Tier::Commit);
    assert_eq!(tier("entry_send"), Tier::External);
    let d = Registry::<App>::get("entry_issue_prepare").unwrap();
    assert_eq!(d.prepares, Some("entry_issue_confirm"));
    assert!(
        Registry::<App>::get("entry_issue_confirm")
            .unwrap()
            .consumes_confirmation
    );
    assert_eq!(
        Registry::<App>::get("entry_add").unwrap().errors,
        &["period_closed"]
    );
    assert_eq!(
        Registry::<App>::get("entry_settle").unwrap().confirm,
        Confirm::HumanForAgents
    );
}

#[test]
fn a_commit_command_needs_can_commit_and_says_needs_confirmation() {
    let agent = caller(CallerKind::Agent, Scope::Write, false);
    let e = run(
        "entry_issue_confirm",
        json!({"confirmation_id": "c"}),
        &agent,
    )
    .unwrap_err();
    assert_eq!(e.code(), "needs_confirmation");
    assert_eq!(e.http_status(), 403);
    // the prepare half is open to the same agent
    assert!(run("entry_issue_prepare", json!({}), &agent).is_ok());
    // a caller allowed to commit passes
    let human = caller(CallerKind::Human, Scope::Write, true);
    assert!(
        run(
            "entry_issue_confirm",
            json!({"confirmation_id": "c"}),
            &human
        )
        .is_ok()
    );
}

#[test]
fn scope_still_applies_and_admin_tier_needs_admin_scope() {
    let w = caller(CallerKind::Human, Scope::Write, true);
    let e = run("entry_purge", json!({}), &w).unwrap_err();
    assert_eq!(e.code(), "forbidden");
    let r = caller(CallerKind::Human, Scope::Read, true);
    assert_eq!(
        run(
            "entry_add",
            json!({"entity_id": Id::from_u128(1), "text": "x"}),
            &r
        )
        .unwrap_err()
        .code(),
        "forbidden"
    );
}

#[test]
fn capabilities_gate_integrations_and_agents_but_not_humans() {
    let mut integ = caller(CallerKind::Integration, Scope::Write, false);
    assert_eq!(
        run("entry_ingest", json!({}), &integ).unwrap_err().code(),
        "forbidden",
        "no capability"
    );
    integ.capabilities = vec!["events:write".into()];
    assert!(run("entry_ingest", json!({}), &integ).is_ok());
    assert_eq!(
        run("entry_list", json!({}), &integ).unwrap_err().code(),
        "forbidden",
        "an integration may call its capability and nothing else"
    );
    let human = caller(CallerKind::Human, Scope::Write, true);
    assert!(run("entry_ingest", json!({}), &human).is_ok());
    let agent = caller(CallerKind::Agent, Scope::Write, false);
    assert_eq!(
        run("entry_ingest", json!({}), &agent).unwrap_err().code(),
        "forbidden"
    );
}

#[test]
fn human_for_agents_blocks_agents_without_commit_rights_only() {
    let agent = caller(CallerKind::Agent, Scope::Write, false);
    assert_eq!(
        run("entry_settle", json!({}), &agent).unwrap_err().code(),
        "needs_confirmation"
    );
    let mut trusted = agent.clone();
    trusted.can_commit = true;
    assert!(run("entry_settle", json!({}), &trusted).is_ok());
    assert!(
        run(
            "entry_settle",
            json!({}),
            &caller(CallerKind::Human, Scope::Write, false)
        )
        .is_ok()
    );
}

#[test]
fn entity_scope_restricts_commands_that_declare_it() {
    let mine = Id::from_u128(1);
    let theirs = Id::from_u128(2);
    let mut c = caller(CallerKind::Human, Scope::Write, true);
    c.entities = vec![mine];
    assert!(run("entry_add", json!({"entity_id": mine, "text": "x"}), &c).is_ok());
    let e = run("entry_add", json!({"entity_id": theirs, "text": "x"}), &c).unwrap_err();
    assert_eq!(e.code(), "forbidden");
    // no entity in the input of a scoped command: refused too (fail closed)
    assert!(run("entry_add", json!({"text": "x"}), &c).is_err());
    // empty entity list = all entities
    c.entities.clear();
    assert!(run("entry_add", json!({"entity_id": theirs, "text": "x"}), &c).is_ok());
}

#[test]
fn legacy_flags_still_apply_through_the_caller_options() {
    let mut c = caller(CallerKind::Human, Scope::Write, true);
    c.opts.has_idempotency_key = false;
    assert_eq!(
        run("entry_issue_confirm", json!({"confirmation_id": "c"}), &c)
            .unwrap_err()
            .code(),
        "idempotency_key_required"
    );
}

#[test]
fn effects_are_returned_with_the_ops_and_only_on_success() {
    let c = caller(CallerKind::Human, Scope::Write, true);
    let out = run(
        "entry_add",
        json!({"entity_id": Id::from_u128(1), "text": "hi"}),
        &c,
    )
    .unwrap();
    assert_eq!(out.ops.len(), 1);
    assert_eq!(out.effects.len(), 1);
    assert_eq!(out.effects[0].kind, "notify");
    assert!(out.effects[0].key.starts_with("added-"));
    assert_eq!(out.effects[0].payload["text"], "hi");
    // a failing handler leaves no effect behind, a second call starts clean
    let log = OpLog::<App>::new();
    let ctx = App::ctx_from_env(&log, env());
    assert!(Registry::<App>::dispatch_scoped(&log, &ctx, "entry_fail", json!({}), &c).is_err());
    let again = Registry::<App>::dispatch_scoped(&log, &ctx, "entry_list", json!({}), &c).unwrap();
    assert_eq!(again.effects, vec![]);
    // effects survive JSON (they are queued in a table)
    let v = serde_json::to_value(&out.effects[0]).unwrap();
    assert_eq!(
        serde_json::from_value::<SideEffect>(v).unwrap(),
        out.effects[0]
    );
}

#[test]
fn visibility_hides_commit_tools_from_callers_who_cannot_commit() {
    let def = |n| Registry::<App>::get(n).unwrap();
    let agent = caller(CallerKind::Agent, Scope::Write, false);
    let human = caller(CallerKind::Human, Scope::Write, true);
    assert!(!Registry::<App>::visible(
        def("entry_issue_confirm"),
        &agent
    ));
    assert!(Registry::<App>::visible(def("entry_issue_confirm"), &human));
    assert!(Registry::<App>::visible(def("entry_issue_prepare"), &agent));
    assert!(Registry::<App>::visible(def("entry_list"), &agent));
    let mut integ = caller(CallerKind::Integration, Scope::Write, false);
    assert!(!Registry::<App>::visible(def("entry_list"), &integ));
    integ.capabilities = vec!["events:write".into()];
    assert!(Registry::<App>::visible(def("entry_ingest"), &integ));
    assert!(!Registry::<App>::visible(def("entry_add"), &integ));
}

#[test]
fn the_catalog_and_registry_json_carry_the_new_fields() {
    let cat = Catalog::build::<App>();
    let m = cat.get("entry_issue_confirm").unwrap();
    assert_eq!(m.tier, Tier::Commit);
    assert!(m.server_only && m.consumes_confirmation);
    let p = cat.get("entry_issue_prepare").unwrap();
    assert_eq!(p.prepares, Some("entry_issue_confirm"));
    let j = kit_registry::engine::registry_json::<App>();
    let v: serde_json::Value = serde_json::from_str(&j).unwrap();
    let by = |n: &str| {
        v.as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == n)
            .unwrap()
            .clone()
    };
    assert_eq!(by("entry_issue_confirm")["tier"], "commit");
    assert_eq!(by("entry_issue_confirm")["server_only"], true);
    assert_eq!(by("entry_ingest")["capability"], "events:write");
    assert_eq!(by("entry_list")["tier"], "read");
}

#[test]
fn the_browser_surface_answers_needs_server_for_server_only_commands() {
    let mut e = Engine::<App>::new();
    let ctx = serde_json::to_string(&json!({
        "now": 1_700_000_000_000_i64, "tz_offset_min": 0,
        "device": Id::from_u128(0xd).to_string(), "id_base": Id::from_u128(0x77).to_string()
    }))
    .unwrap();
    // the core engine (host tests, server) runs everything
    assert!(
        e.dispatch("entry_issue_confirm", r#"{"confirmation_id":"c"}"#, &ctx)
            .is_ok()
    );
    // the client surface (what wasm exports) refuses
    let err = e
        .dispatch_client("entry_issue_confirm", r#"{"confirmation_id":"c"}"#, &ctx)
        .unwrap_err();
    assert_eq!(err.code, "needs_server");
    assert!(e.dispatch_client("entry_list", "{}", &ctx).is_ok());
    // Prepare and Commit tiers are server only even without the explicit flag
    assert!(
        Registry::<App>::get("entry_issue_prepare")
            .unwrap()
            .needs_server()
    );
    assert!(!Registry::<App>::get("entry_add").unwrap().needs_server());
    // single op apply and chain verification over a list (the wasm `apply` and `verify_chain` exports)
    let out: serde_json::Value = serde_json::from_str(
        &e.dispatch_apply(
            "entry_add",
            &json!({"entity_id": Id::from_u128(1), "text": "x"}).to_string(),
            &ctx,
        )
        .unwrap(),
    )
    .unwrap();
    let op = out["ops"][0].clone();
    let mut other = Engine::<App>::new();
    let r: serde_json::Value =
        serde_json::from_str(&other.apply(&op.to_string()).unwrap()).unwrap();
    assert_eq!(r["status"], "new");
    let r: serde_json::Value =
        serde_json::from_str(&other.apply(&op.to_string()).unwrap()).unwrap();
    assert_eq!(r["status"], "duplicate");
    let v: serde_json::Value =
        serde_json::from_str(&Engine::<App>::verify_ops(&json!([op]).to_string())).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(Engine::<App>::new().derive(&ctx).unwrap(), "null");
}

#[test]
fn a_delegated_commit_command_opens_to_an_agent_holding_the_capability_and_nothing_else() {
    let mut agent = caller(CallerKind::Agent, Scope::Write, false);
    // without the capability: refused, and the tool is not listed
    let d = Registry::<App>::get("entry_classify").unwrap();
    assert!(d.delegated);
    assert_eq!(
        run("entry_classify", json!({}), &agent)
            .unwrap_err()
            .http_status(),
        403
    );
    assert!(!Registry::<App>::visible(d, &agent));
    agent.capabilities = vec!["classify".into()];
    assert!(run("entry_classify", json!({}), &agent).is_ok());
    // a delegated commit always names its attempt
    let mut keyless = agent.clone();
    keyless.opts.has_idempotency_key = false;
    assert_eq!(
        run("entry_classify", json!({}), &keyless)
            .unwrap_err()
            .code(),
        "idempotency_key_required"
    );
    assert!(Registry::<App>::visible(d, &agent));
    // the capability opens nothing else: other commit commands and hand overs stay refused
    for other in ["entry_issue_confirm", "entry_settle"] {
        let input = json!({"confirmation_id": "c"});
        assert_eq!(
            run(other, input, &agent).unwrap_err().http_status(),
            403,
            "{other}"
        );
    }
    // an integration holding the same string gets nothing: delegation is for agents
    let mut integ = caller(CallerKind::Integration, Scope::Write, false);
    integ.capabilities = vec!["classify".into()];
    assert!(run("entry_classify", json!({}), &integ).is_err());
}

//! OpenAPI 3.1 document.
//!
//! Fixed endpoints are annotated with `utoipa`; the registry endpoints
//! (`/commands/{name}` per command and every alias of the alias table) are
//! generated here from the registry's JSON Schemas, so the document can never
//! drift from the code that serves it.

use crate::api;
use crate::app::{Executed, IngestReport, Rejected};
use crate::backup::BackupInfo;
use crate::domain::ServerApp;
use crate::domain::{Alias, Verb};
use crate::push_api;
use kit_registry::{Catalog, CommandMeta};
use serde_json::{Map, Value, json};
use utoipa::OpenApi;

#[derive(OpenApi)]
#[openapi(
    paths(
        api::healthz,
        api::readyz,
        api::metrics,
        api::meta,
        api::chain,
        api::sync_push,
        api::sync_pull,
        api::sync_events,
        api::tokens_list,
        api::tokens_create,
        api::tokens_revoke,
        api::pair_create,
        api::commit_grant,
        api::devices_list,
        api::devices_revoke,
        api::pair_claim,
        api::admin_backup,
        api::export,
        api::import,
        push_api::config,
        push_api::subscribe,
        push_api::subscription,
        push_api::unsubscribe,
        push_api::set_prefs,
        push_api::test,
        push_api::due
    ),
    components(schemas(
        api::Problem,
        api::Health,
        api::Meta,
        api::ChainStatus,
        api::PushRequest,
        api::PushResponse,
        api::PullItem,
        api::PullResponse,
        api::TokenInfo,
        api::TokenCreate,
        api::TokenCreated,
        api::CommitGrant,
        api::DeviceInfo,
        api::PairCreate,
        api::PairCreated,
        api::PairClaim,
        api::PairClaimed,
        api::ExportDoc,
        api::ImportDoc,
        push_api::PushConfig,
        push_api::PushKeys,
        push_api::PushSubscribe,
        push_api::PushDevice,
        push_api::PushEndpoint,
        push_api::PushPrefsSet,
        push_api::PushTested,
        crate::domain::Notification,
        push_api::NotificationsDue,
        BackupInfo,
        Executed,
        IngestReport,
        Rejected,
        kit_oplog::OpWire,
        kit_registry::Scope
    ))
)]
struct ApiDoc;

const COMMON_DESCRIPTION: &str = "Every command of the registry is reachable as \
`POST /api/v1/commands/{name}` (body = command input) and, for convenience, through resource-style \
aliases generated from the same registry. Mutating calls accept an `Idempotency-Key` header (required by commands whose \
`x-kit-idempotency` is `key_required`); commands with `x-kit-needs-confirmation` need `X-Confirm: true`. \
Errors are RFC 9457 `application/problem+json` with the stable error code in `code`. \
MCP (streamable HTTP) is served at `/mcp` with the same bearer auth and the same commands as tools.";

fn problem_ref() -> Value {
    json!({"content": {"application/problem+json": {"schema": {"$ref": "#/components/schemas/Problem"}}}})
}

fn problem_response(desc: &str) -> Value {
    let mut v = problem_ref();
    v["description"] = json!(desc);
    v
}

fn rewrite_refs(v: &mut Value) {
    match v {
        Value::Object(m) => {
            m.remove("$schema");
            if let Some(Value::String(r)) = m.get_mut("$ref")
                && let Some(rest) = r.strip_prefix("#/$defs/")
            {
                *r = format!("#/components/schemas/{rest}");
            }
            for (_, x) in m.iter_mut() {
                rewrite_refs(x);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(rewrite_refs),
        _ => {}
    }
}

/// Move a schemars root schema into `components.schemas` and return a `$ref` to it.
fn hoist(schemas: &mut Map<String, Value>, fallback: &str, root: &Value) -> Value {
    let mut root = root.clone();
    let mut defs = Map::new();
    if let Some(Value::Object(d)) = root.as_object_mut().and_then(|o| o.remove("$defs")) {
        defs = d;
    }
    let name = root
        .get("title")
        .and_then(Value::as_str)
        .map_or_else(|| fallback.to_owned(), str::to_owned);
    rewrite_refs(&mut root);
    for (k, mut d) in defs {
        rewrite_refs(&mut d);
        schemas.entry(k).or_insert(d);
    }
    schemas.entry(name.clone()).or_insert(root);
    json!({ "$ref": format!("#/components/schemas/{name}") })
}

fn idempotency_param() -> Value {
    json!({
        "name": "Idempotency-Key", "in": "header", "required": false,
        "description": "Retrying a mutating call with the same key (per token, 24 h) returns the first result without applying it again.",
        "schema": {"type": "string", "minLength": 1, "maxLength": 200}
    })
}

fn envelope(output: &Value) -> Value {
    json!({
        "type": "object",
        "required": ["output", "ops_applied", "cursor"],
        "properties": {
            "output": output,
            "ops_applied": {"type": "array", "items": {"type": "string"}, "description": "ids of the ops appended by this call"},
            "cursor": {"type": "integer", "format": "int64", "description": "server cursor after the call"}
        }
    })
}

fn responses(c: &CommandMeta, output_ref: &Value) -> Value {
    let mut r = json!({
        "200": {"description": "Command result", "content": {"application/json": {"schema": envelope(output_ref)}}},
        "401": problem_response("Missing or invalid token"),
        "403": problem_response("The token scope is below the command's scope"),
        "428": problem_response("The command needs explicit confirmation (`X-Confirm: true`)"),
        "404": problem_response("Unknown command or entity"),
        "422": problem_response("Invalid input (`bad_input`, `invalid_value`, `invalid_op`)"),
    });
    if c.scope != kit_registry::Scope::Read {
        r["409"] = problem_response("Conflict, or Idempotency-Key reused with a different request");
    }
    r
}

fn query_params(c: &CommandMeta, schemas: &mut Map<String, Value>) -> Vec<Value> {
    let Some(props) = c.input_schema.get("properties").and_then(Value::as_object) else {
        return vec![];
    };
    let defs = c.input_schema.get("$defs").cloned();
    props
        .iter()
        .map(|(name, s)| {
            let mut s = s.clone();
            rewrite_refs(&mut s);
            if let Some(Value::Object(d)) = &defs {
                for (k, v) in d {
                    let mut v = v.clone();
                    rewrite_refs(&mut v);
                    schemas.entry(k.clone()).or_insert(v);
                }
            }
            let description = s.get("description").cloned();
            let mut p = json!({"name": name, "in": "query", "required": false, "schema": s});
            if let Some(d) = description {
                p["description"] = d;
            }
            p
        })
        .collect()
}

fn operation(
    c: &CommandMeta,
    id: String,
    summary: &str,
    tag: &str,
    verb: Verb,
    path_param: bool,
    input_ref: &Value,
    output_ref: &Value,
    schemas: &mut Map<String, Value>,
) -> Value {
    let mut params = Vec::new();
    if path_param {
        params.push(
            json!({"name": "id", "in": "path", "required": true, "schema": {"type": "string"}}),
        );
    }
    if matches!(verb, Verb::Get | Verb::Delete) {
        params.extend(query_params(c, schemas));
    }
    if c.scope != kit_registry::Scope::Read {
        let mut p = idempotency_param();
        p["required"] = json!(c.idempotency == kit_registry::Idempotency::KeyRequired);
        params.push(p);
    }
    if c.needs_confirmation {
        params.push(json!({
            "name": "X-Confirm", "in": "header", "required": true,
            "description": "Must be `true`: the caller explicitly confirms this sensitive command (otherwise 428 `confirmation_required`).",
            "schema": {"type": "string", "enum": ["true"]}
        }));
    }
    let mut op = json!({
        "operationId": id,
        "tags": [tag],
        "summary": summary,
        "description": c.description,
        "security": [{"bearer": []}],
        "x-kit-command": c.name,
        "x-kit-scope": c.scope.as_str(),
        "x-kit-idempotency": c.idempotency.as_str(),
        "x-kit-needs-confirmation": c.needs_confirmation,
        "parameters": params,
        "responses": responses(c, output_ref),
    });
    // Extensions appear only when a command uses them, so an app that does not (Lilac) keeps its document unchanged.
    if c.tier != kit_registry::Tier::default_for(c.scope) {
        op["x-kit-tier"] = json!(c.tier.as_str());
    }
    if let Some(cap) = c.capability {
        op["x-kit-capability"] = json!(cap);
    }
    if c.delegated {
        op["x-kit-delegated"] = json!(true);
    }
    if c.server_only {
        op["x-kit-server-only"] = json!(true);
    }
    if let Some(commit) = c.prepares {
        op["x-kit-prepares"] = json!(commit);
    }
    if c.consumes_confirmation {
        op["x-kit-consumes-confirmation"] = json!(true);
    }
    if !c.errors.is_empty() {
        op["x-kit-errors"] = json!(c.errors);
    }
    if !matches!(verb, Verb::Get | Verb::Delete) {
        op["requestBody"] = json!({
            "required": false,
            "content": {"application/json": {"schema": input_ref, "example": c.example}}
        });
    }
    op
}

fn resource_tag(path: &str) -> String {
    path.trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or("misc")
        .to_owned()
}

/// Build the complete OpenAPI document.
pub fn build<D: ServerApp>(catalog: &Catalog) -> Value {
    let mut doc = serde_json::to_value(ApiDoc::openapi()).unwrap_or(Value::Null);
    doc["openapi"] = json!("3.1.0");
    doc["info"] = json!({
        "title": D::TITLE,
        "version": env!("CARGO_PKG_VERSION"),
        "description": format!("{}\n\n{COMMON_DESCRIPTION}", D::DESCRIPTION),
        "license": {"name": "Apache-2.0 OR MIT"}
    });
    doc["servers"] = json!([{"url": "/", "description": "same origin"}]);
    doc["tags"] = json!([
        {"name": "meta", "description": "Health and version"},
        {"name": "commands", "description": "The core command registry (one path per command)"},
        {"name": "sync", "description": "Op log push/pull and change notifications"},
        {"name": "admin", "description": "Tokens, backup, export and import (admin scope)"},
        {"name": "pairing", "description": "One-time codes that connect a new device without typing a token"},
        {"name": "push", "description": "Web Push: VAPID key, device subscriptions and preferences, and the notifications-due list for pollers"}
    ]);

    let mut schemas = doc["components"]["schemas"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    // utoipa nests generics oddly for plain Value fields; make sure they are objects.
    let mut paths = doc["paths"].as_object().cloned().unwrap_or_default();

    let mut input_refs: std::collections::BTreeMap<&str, (Value, Value)> =
        std::collections::BTreeMap::new();
    for c in catalog.0.iter() {
        let input_ref = hoist(&mut schemas, &format!("{}_input", c.name), &c.input_schema);
        let output_ref = hoist(
            &mut schemas,
            &format!("{}_output", c.name),
            &c.output_schema,
        );
        input_refs.insert(c.name, (input_ref.clone(), output_ref.clone()));
        let op = operation(
            c,
            format!("command_{}", c.name),
            c.description
                .split(". ")
                .next()
                .unwrap_or(c.description)
                .trim_end_matches('.'),
            "commands",
            Verb::Post,
            false,
            &input_ref,
            &output_ref,
            &mut schemas,
        );
        paths.insert(
            format!("/api/v1/commands/{}", c.name),
            json!({ "post": op }),
        );
    }
    paths.insert(
        "/api/v1/commands".into(),
        json!({"get": {
            "operationId": "commands_list", "tags": ["commands"],
            "summary": "List the command registry with JSON Schemas",
            "security": [{"bearer": []}],
            "responses": {
                "200": {"description": "All commands", "content": {"application/json": {"schema": {
                    "type": "array", "items": {"type": "object",
                        "required": ["name", "scope", "description", "example", "input_schema", "output_schema"],
                        "properties": {
                            "name": {"type": "string"},
                            "scope": {"$ref": "#/components/schemas/Scope"},
                            "description": {"type": "string"},
                            "example": {},
                            "input_schema": {"type": "object"},
                            "output_schema": {"type": "object"}
                        }}}}}},
                "401": problem_response("Missing or invalid token")
            }
        }}),
    );
    for alias in D::aliases() {
        add_alias(&mut paths, &mut schemas, catalog, alias, &input_refs);
    }

    doc["paths"] = Value::Object(paths);
    doc["components"]["schemas"] = Value::Object(schemas);
    doc["components"]["securitySchemes"] = json!({
        "bearer": {"type": "http", "scheme": "bearer", "description": "`Authorization: Bearer lil_...` (read, write or admin scope)"}
    });
    doc
}

fn add_alias(
    paths: &mut Map<String, Value>,
    schemas: &mut Map<String, Value>,
    catalog: &Catalog,
    alias: &Alias,
    refs: &std::collections::BTreeMap<&str, (Value, Value)>,
) {
    let Some(c) = catalog.get(alias.command) else {
        return;
    };
    let (input_ref, output_ref) = refs.get(alias.command).cloned().unwrap_or_default();
    let mut op = operation(
        c,
        format!("alias_{}_{}", alias.verb.as_str(), alias.command),
        alias.summary,
        &resource_tag(alias.path),
        alias.verb,
        alias.id_field.is_some(),
        &input_ref,
        &output_ref,
        schemas,
    );
    if let Some(f) = alias.id_field {
        let d = format!(
            "{}\n\nAlias of command `{}`: the `{{id}}` path parameter is merged into the input as `{f}`.",
            c.description, c.name
        );
        op["description"] = json!(d);
    } else {
        op["description"] = json!(format!(
            "{}\n\nAlias of command `{}`.",
            c.description, c.name
        ));
    }
    let key = format!("/api/v1{}", alias.path);
    let item = paths.entry(key).or_insert_with(|| json!({}));
    item[alias.verb.as_str()] = op;
}

/// Pretty JSON text of the document (what `docs/openapi.json` contains).
pub fn pretty<D: ServerApp>(catalog: &Catalog) -> String {
    let mut s = serde_json::to_string_pretty(&build::<D>(catalog)).unwrap_or_default();
    s.push('\n');
    s
}

//! Registry-driven REST: `POST /api/v1/commands/{name}` plus the app's table of ergonomic aliases
//! (`ServerApp::aliases`, for example `GET /counters`, `POST /counters/{id}/incr`).
//!
//! Every endpoint here calls [`AppState::execute_with`], so scope checks, confirmation, idempotency and
//! persistence are identical for REST, MCP and the aliases. A command flagged `needs_confirmation` needs the
//! header `X-Confirm: true`.

use crate::api::parse_body;
use crate::app::{AppState, Executed};
use crate::auth::AuthInfo;
use crate::domain::{Alias, ServerApp, Verb};
use crate::error::{ApiError, ApiResult};
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, RawPathParams, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{MethodRouter, delete, get, patch, post, put};
use axum::{Extension, Router};
use kit_registry::CommandMeta;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// `X-Confirm: true` explicitly confirms a sensitive command.
fn confirmed(h: &HeaderMap) -> bool {
    h.get("x-confirm")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
}

fn idempotency_key(h: &HeaderMap) -> ApiResult<Option<String>> {
    let Some(v) = h.get("idempotency-key") else {
        return Ok(None);
    };
    let s = v
        .to_str()
        .ok()
        .map(str::trim)
        .filter(|s| {
            !s.is_empty() && s.len() <= 200 && s.bytes().all(|b| (0x21..=0x7e).contains(&b))
        })
        .ok_or_else(|| {
            ApiError::bad_request(
                "invalid_idempotency_key",
                "Idempotency-Key must be 1-200 visible ASCII characters",
            )
        })?;
    Ok(Some(s.to_owned()))
}

fn schema_types(schema: &Value) -> Vec<String> {
    let mut out = Vec::new();
    match schema.get("type") {
        Some(Value::String(t)) => out.push(t.clone()),
        Some(Value::Array(a)) => out.extend(a.iter().filter_map(Value::as_str).map(str::to_owned)),
        _ => {}
    }
    for k in ["anyOf", "oneOf"] {
        if let Some(Value::Array(alts)) = schema.get(k) {
            for alt in alts {
                out.extend(schema_types(alt));
            }
        }
    }
    out
}

/// Turn query-string pairs into a JSON object, typing values by the input schema
/// (`true`/`false`, integers, numbers, comma separated arrays; strings stay strings).
pub fn coerce_query(pairs: Vec<(String, String)>, input_schema: &Value) -> Map<String, Value> {
    let props = input_schema.get("properties");
    let mut out = Map::new();
    for (k, v) in pairs {
        let types = props
            .and_then(|p| p.get(&k))
            .map(schema_types)
            .unwrap_or_default();
        let has = |t: &str| types.iter().any(|x| x == t);
        let val = if has("string") && !has("boolean") && !has("integer") && !has("number") {
            Value::String(v)
        } else if has("boolean") && (v == "true" || v == "false") {
            Value::Bool(v == "true")
        } else if has("integer") && v.parse::<i64>().is_ok() {
            Value::from(v.parse::<i64>().unwrap_or_default())
        } else if has("number") && v.parse::<f64>().is_ok() {
            serde_json::Number::from_f64(v.parse::<f64>().unwrap_or_default())
                .map_or(Value::String(v), Value::Number)
        } else if has("array") {
            Value::Array(v.split(',').map(|s| Value::String(s.to_owned())).collect())
        } else {
            Value::String(v)
        };
        out.insert(k, val);
    }
    out
}

/// `GET /api/v1/commands`: the registry with schemas.
pub async fn commands_list<D: ServerApp>(
    State(app): State<AppState<D>>,
    Extension(auth): Extension<AuthInfo>,
) -> ApiResult<Json<Vec<CommandMeta>>> {
    auth.require(kit_registry::Scope::Read)?;
    Ok(Json(app.0.catalog.0.as_ref().clone()))
}

/// `POST /api/v1/commands/{name}`: run a command.
pub async fn command_post<D: ServerApp>(
    State(app): State<AppState<D>>,
    Extension(auth): Extension<AuthInfo>,
    Path(name): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Json<Executed>> {
    let input = parse_body(&body)?;
    let key = idempotency_key(&headers)?;
    let confirmed = confirmed(&headers);
    Ok(Json(
        app.execute_with(&auth, &name, input, key, confirmed)
            .await?,
    ))
}

#[allow(clippy::too_many_arguments)]
async fn alias_call<D: ServerApp>(
    app: AppState<D>,
    auth: AuthInfo,
    alias: &'static Alias,
    params: RawPathParams,
    query: Vec<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Json<Executed>> {
    let mut obj = match alias.verb {
        Verb::Get | Verb::Delete => {
            let schema = app
                .0
                .catalog
                .get(alias.command)
                .map_or(Value::Null, |c| c.input_schema.clone());
            coerce_query(query, &schema)
        }
        _ => match parse_body(&body)? {
            Value::Null => Map::new(),
            Value::Object(m) => m,
            _ => {
                return Err(ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "bad_input",
                    "the request body must be a JSON object",
                ));
            }
        },
    };
    if let Some(field) = alias.id_field {
        let id = params
            .iter()
            .find(|(k, _)| *k == "id")
            .map(|(_, v)| v.to_owned())
            .ok_or_else(|| ApiError::not_found("missing id"))?;
        obj.insert(field.to_owned(), Value::String(id));
    }
    let key = idempotency_key(&headers)?;
    let confirmed = confirmed(&headers);
    Ok(Json(
        app.execute_with(&auth, alias.command, Value::Object(obj), key, confirmed)
            .await?,
    ))
}

fn alias_route<D: ServerApp>(alias: &'static Alias) -> MethodRouter<AppState<D>> {
    let h = move |State(app): State<AppState<D>>,
                  Extension(auth): Extension<AuthInfo>,
                  params: RawPathParams,
                  Query(q): Query<Vec<(String, String)>>,
                  headers: HeaderMap,
                  body: Bytes| async move {
        alias_call(app, auth, alias, params, q, headers, body).await
    };
    match alias.verb {
        Verb::Get => get(h),
        Verb::Post => post(h),
        Verb::Put => put(h),
        Verb::Patch => patch(h),
        Verb::Delete => delete(h),
    }
}

/// Router (relative to `/api/v1`) with the command endpoints and every alias.
pub fn router<D: ServerApp>() -> Router<AppState<D>> {
    let mut by_path: BTreeMap<&'static str, MethodRouter<AppState<D>>> = BTreeMap::new();
    for alias in D::aliases() {
        let r = alias_route::<D>(alias);
        let merged = match by_path.remove(alias.path) {
            Some(existing) => existing.merge(r),
            None => r,
        };
        by_path.insert(alias.path, merged);
    }
    let mut router = Router::new()
        .route("/commands", get(commands_list))
        .route("/commands/{name}", post(command_post));
    for (path, mr) in by_path {
        router = router.route(path, mr);
    }
    router
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn query_values_follow_the_schema() {
        let schema = json!({"properties": {
            "include_archived": {"type": "boolean"},
            "days": {"type": ["integer", "null"]},
            "kind": {"anyOf": [{"type": "string"}, {"type": "null"}]},
            "name": {"type": "string"},
            "tags": {"type": "array"}
        }});
        let q = coerce_query(
            vec![
                ("include_archived".into(), "true".into()),
                ("days".into(), "30".into()),
                ("kind".into(), "habit".into()),
                ("name".into(), "123".into()),
                ("tags".into(), "a,b".into()),
                ("unknown".into(), "7".into()),
            ],
            &schema,
        );
        assert_eq!(q["include_archived"], json!(true));
        assert_eq!(q["days"], json!(30));
        assert_eq!(q["kind"], json!("habit"));
        assert_eq!(q["name"], json!("123"), "string stays a string");
        assert_eq!(q["tags"], json!(["a", "b"]));
        assert_eq!(q["unknown"], json!("7"));
    }

    #[test]
    fn idempotency_header_validation() {
        let mut h = HeaderMap::new();
        assert_eq!(idempotency_key(&h).unwrap(), None);
        h.insert("idempotency-key", "abc-123".parse().unwrap());
        assert_eq!(idempotency_key(&h).unwrap().as_deref(), Some("abc-123"));
        h.insert("idempotency-key", "has space".parse().unwrap());
        assert!(idempotency_key(&h).is_err());
        h.insert("idempotency-key", "x".repeat(201).parse().unwrap());
        assert!(idempotency_key(&h).is_err());
    }
}

//! Fixed (non registry) endpoints: meta, sync, tokens, backup, export/import.
//! Registry-driven endpoints live in `rest.rs`.

use crate::app::{AppState, IngestReport, Rejected};
use crate::auth::AuthInfo;
use crate::backup::{self, BackupInfo};
use crate::domain::{Payload, ServerApp};
use crate::error::{ApiError, ApiResult};
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures::StreamExt;
use kit_oplog::OpWire;
use kit_registry::Scope;
use kit_store::tokens::{generate_pairing_code, generate_token, hash_token};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::convert::Infallible;
use std::time::Duration;
use utoipa::ToSchema;

/// Default and maximum page size of `sync/pull`.
const PULL_DEFAULT: usize = 500;
const PULL_MAX: usize = 2000;

/// RFC 9457 problem document (shape of every error body).
#[derive(Debug, Serialize, ToSchema)]
pub struct Problem {
    /// `urn:lilac:problem:<code>`.
    pub r#type: String,
    /// HTTP reason phrase.
    pub title: String,
    /// HTTP status.
    pub status: u16,
    /// Human readable explanation.
    pub detail: String,
    /// Stable machine code (`bad_input`, `not_found`, `forbidden`, `unauthorized`, ...).
    pub code: String,
}

/// `GET /healthz` body.
#[derive(Debug, Serialize, ToSchema)]
pub struct Health {
    /// Always `ok` when the database answers.
    pub status: String,
}

/// `GET /api/v1/meta` body.
#[derive(Debug, Serialize, ToSchema)]
pub struct Meta {
    /// App name.
    pub app: String,
    /// Crate version.
    pub version: String,
    /// Build identifier (`KIT_BUILD` at compile time, else `dev`).
    pub build: String,
    /// SQLite schema version (`PRAGMA user_version`).
    pub db_schema_version: i64,
    /// Number of ops stored.
    pub op_count: i64,
    /// Highest op sequence (the sync cursor).
    pub cursor: i64,
    /// Device id the server writes its own ops with.
    pub device_id: String,
    /// Time zone used for "today".
    pub timezone: String,
    /// Whether the application encrypts the database file: `sqlcipher` or `plaintext`.
    pub at_rest: String,
    /// The https address of this server when it has one (`LILAC_PUBLIC_HTTPS_URL`), for pages opened over http.
    pub public_https_url: Option<String>,
}

/// `POST /api/v1/sync/push` request.
#[derive(Debug, Deserialize, ToSchema)]
pub struct PushRequest {
    /// Id of the pushing device (informational, ops carry their own `device`).
    pub device_id: String,
    /// Ops in the core wire format.
    pub ops: Vec<OpWire>,
}

/// `POST /api/v1/sync/push` response.
#[derive(Debug, Serialize, ToSchema)]
pub struct PushResponse {
    /// Ids stored for the first time.
    pub accepted: Vec<String>,
    /// Ids the server already had (retries are safe).
    pub duplicates: Vec<String>,
    /// Ops refused (invalid payload, id re-used with other content, HLC more than 24 h ahead).
    pub rejected: Vec<Rejected>,
    /// Highest sequence after the push.
    pub server_cursor: i64,
}

/// One pulled op.
#[derive(Debug, Serialize, ToSchema)]
pub struct PullItem {
    /// Server sequence.
    pub seq: i64,
    /// The op.
    pub op: OpWire,
}

/// `GET /api/v1/sync/pull` response.
#[derive(Debug, Serialize, ToSchema)]
pub struct PullResponse {
    /// Ops with `seq > after`, ascending.
    pub ops: Vec<PullItem>,
    /// Cursor to use as `after` next time.
    pub next_cursor: i64,
    /// More ops are waiting.
    pub has_more: bool,
}

/// `GET /api/v1/sync/pull` query.
#[derive(Debug, Deserialize)]
pub struct PullQuery {
    /// Return ops with a larger sequence (default 0).
    #[serde(default)]
    pub after: i64,
    /// Page size (default 500, max 2000).
    pub limit: Option<usize>,
}

/// A token as listed (never contains the secret).
#[derive(Debug, Serialize, ToSchema)]
pub struct TokenInfo {
    /// Id used for revocation.
    pub id: i64,
    /// Label.
    pub name: String,
    /// Scope.
    pub scope: Scope,
    /// Creation time (ms since epoch).
    pub created_at: i64,
    /// Last use (ms), if any.
    pub last_used_at: Option<i64>,
    /// Revocation time (ms), if revoked.
    pub revoked_at: Option<i64>,
}

/// `POST /api/v1/tokens` request.
#[derive(Debug, Deserialize, ToSchema)]
pub struct TokenCreate {
    /// Label (1-80 characters).
    pub name: String,
    /// Scope of the new token.
    pub scope: Scope,
}

/// `POST /api/v1/tokens` response: the only time the secret is shown.
#[derive(Debug, Serialize, ToSchema)]
pub struct TokenCreated {
    /// Token metadata.
    #[serde(flatten)]
    pub info: TokenInfo,
    /// The secret (`lil_...`). Store it now: only its hash is kept.
    pub token: String,
}

/// `POST /api/v1/pair` request (every field optional).
#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct PairCreate {
    /// Lifetime in seconds. Default and maximum 300 (5 minutes); an admin token may ask for up to
    /// 86400 (24 hours), e.g. for a link sent to a person rather than scanned right away.
    pub ttl_seconds: Option<u32>,
}

/// `POST /api/v1/pair` response: a one-time code to hand to the new device.
#[derive(Debug, Serialize, ToSchema)]
pub struct PairCreated {
    /// 16 characters, case-insensitive, valid once. Open `<origin>/#pair=<code>` on the new device.
    pub code: String,
    /// Relative link: `/#pair=<code>`.
    pub path: String,
    /// Expiry (ms since the epoch).
    pub expires_at: i64,
    /// Lifetime that was granted, in seconds.
    pub ttl_seconds: u32,
}

/// `POST /api/v1/pair/claim` request.
#[derive(Debug, Deserialize, ToSchema)]
pub struct PairClaim {
    /// The code from the pairing link.
    pub code: String,
    /// Label of the new device (1-80 characters), becomes the token name.
    pub device_name: Option<String>,
}

/// `POST /api/v1/pair/claim` response.
#[derive(Debug, Serialize, ToSchema)]
pub struct PairClaimed {
    /// A new `write` token for this device (shown once).
    pub token: String,
    /// Row id of the token (see `GET /api/v1/tokens`).
    pub token_id: i64,
    /// Granted scope (`write`, or less when the token that created the code had less).
    pub scope: Scope,
    /// When the token stops working (ms since the epoch), `null` for a token that does not expire. Re-pair before.
    pub expires_at: Option<i64>,
}

/// `GET /api/v1/export` document.
#[derive(Debug, Serialize, ToSchema)]
pub struct ExportDoc {
    /// Always `lilac-export`.
    pub format: String,
    /// Format version.
    pub version: u32,
    /// Export time (ms).
    pub exported_at: i64,
    /// Server device id.
    pub device_id: String,
    /// Cursor at export time.
    pub cursor: i64,
    /// Number of ops.
    pub op_count: usize,
    /// Every op in sequence order.
    pub ops: Vec<OpWire>,
}

/// `POST /api/v1/import` request (an export document or just `{ops}`).
#[derive(Debug, Deserialize, ToSchema)]
pub struct ImportDoc {
    /// Ops in the core wire format.
    pub ops: Vec<OpWire>,
}

/// Parse a JSON body; an empty body is `null`.
pub fn parse_body(body: &Bytes) -> ApiResult<Value> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(Value::Null);
    }
    serde_json::from_slice(body).map_err(|e| {
        ApiError::bad_request(
            "invalid_json",
            format!("request body is not valid JSON: {e}"),
        )
    })
}

fn token_info(t: kit_store::TokenRecord) -> TokenInfo {
    TokenInfo {
        id: t.id,
        name: t.name,
        scope: t.scope,
        created_at: t.created_at,
        last_used_at: t.last_used_at,
        revoked_at: t.revoked_at,
    }
}

// ---- meta --------------------------------------------------------------------

/// Liveness: the database answers.
#[utoipa::path(get, path = "/healthz", tag = "meta",
    responses((status = 200, description = "Service is up", body = Health)))]
pub async fn healthz<D: ServerApp>(State(app): State<AppState<D>>) -> Response {
    let r = app.blocking(|i| Ok(i.store().cursor()?)).await;
    match r {
        Ok(_) => Json(json!({"status": "ok"})).into_response(),
        Err(e) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"status": "unavailable", "detail": e.detail})),
        )
            .into_response(),
    }
}

/// Version, schema version, op count and cursor.
#[utoipa::path(get, path = "/api/v1/meta", tag = "meta", security(("bearer" = [])),
    responses((status = 200, body = Meta),
              (status = 401, body = Problem, content_type = "application/problem+json")))]
pub async fn meta<D: ServerApp>(State(app): State<AppState<D>>) -> ApiResult<Json<Meta>> {
    let device = app.device().to_string();
    let tz = app.0.config.timezone.clone();
    let at_rest = app.0.at_rest().to_owned();
    let https = app
        .0
        .config
        .public_https_url
        .clone()
        .filter(|u| u.starts_with("https://"));
    app.blocking(move |i| {
        Ok(Json(Meta {
            app: D::NAME.to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            build: option_env!("KIT_BUILD").unwrap_or("dev").to_owned(),
            db_schema_version: i.store().schema_version()?,
            op_count: i.store().op_count()?,
            cursor: i.store().cursor()?,
            device_id: device,
            timezone: tz,
            at_rest,
            public_https_url: https,
        }))
    })
    .await
}

// ---- sync --------------------------------------------------------------------

/// Push ops from a device. Idempotent by op id; unknown kinds are stored.
#[utoipa::path(post, path = "/api/v1/sync/push", tag = "sync", security(("bearer" = [])),
    request_body = PushRequest,
    responses((status = 200, body = PushResponse),
              (status = 403, body = Problem, content_type = "application/problem+json"),
              (status = 413, body = Problem, content_type = "application/problem+json")))]
pub async fn sync_push<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
    body: Bytes,
) -> ApiResult<Json<PushResponse>> {
    auth.require(Scope::Write)?;
    let doc = parse_body(&body)?;
    let device = doc
        .get("device_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if device.parse::<kit_hlc::Id>().is_err() {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "bad_input",
            "`device_id` must be a UUID string",
        ));
    }
    let Some(Value::Array(ops)) = doc.get("ops").cloned() else {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "bad_input",
            "`ops` must be an array",
        ));
    };
    let r = app.ingest_pushed(&auth, ops).await?;
    Ok(Json(PushResponse {
        accepted: r.accepted,
        duplicates: r.duplicates,
        rejected: r.rejected,
        server_cursor: r.cursor,
    }))
}

/// Pull ops after a cursor.
#[utoipa::path(get, path = "/api/v1/sync/pull", tag = "sync", security(("bearer" = [])),
    params(("after" = Option<i64>, Query, description = "Return ops with a larger seq (default 0)"),
           ("limit" = Option<usize>, Query, description = "Page size, default 500, max 2000")),
    responses((status = 200, body = PullResponse),
              (status = 401, body = Problem, content_type = "application/problem+json")))]
pub async fn sync_pull<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
    Query(q): Query<PullQuery>,
) -> ApiResult<Json<PullResponse>> {
    auth.require(Scope::Read)?;
    let limit = q.limit.unwrap_or(PULL_DEFAULT).clamp(1, PULL_MAX);
    let after = q.after.max(0);
    // a token limited to some entities only sees the ops of those entities (an op without entity is not shown);
    // the cursor still advances over what was filtered out
    let only = auth.entities.clone();
    app.blocking(move |i| {
        let mut rows = i.store().ops_after::<Payload<D>>(after, limit + 1)?;
        let has_more = rows.len() > limit;
        rows.truncate(limit);
        let next_cursor = rows.last().map_or(after, |r| r.seq);
        if !only.is_empty() {
            rows.retain(|r| r.op.entity_id.is_some_and(|e| only.contains(&e)));
        }
        Ok(Json(PullResponse {
            ops: rows
                .into_iter()
                .map(|r| PullItem {
                    seq: r.seq,
                    op: r.op.to_wire(),
                })
                .collect(),
            next_cursor,
            has_more,
        }))
    })
    .await
}

/// Server-sent events: `ops-available` with `{"cursor": N}` whenever new ops exist.
#[utoipa::path(get, path = "/api/v1/sync/events", tag = "sync", security(("bearer" = [])),
    responses((status = 200, description = "text/event-stream; first event carries the current cursor, a comment line is sent every 15 s",
               content_type = "text/event-stream", body = String)))]
pub async fn sync_events<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
) -> ApiResult<Sse<impl futures::Stream<Item = Result<Event, Infallible>>>> {
    auth.require(Scope::Read)?;
    let Some(permit) = app.0.streams.acquire(auth.token_id) else {
        return Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "too_many_streams",
            "too many open event streams for this token (or in total); close one and retry",
        ));
    };
    let rx = app.subscribe();
    let mut shutdown = app.shutdown_signal();
    let token_id = auth.token_id;
    let state = (rx, false, app.clone(), permit);
    let stream = futures::stream::unfold(state, move |(mut rx, started, app, permit)| async move {
        if started {
            // Wake on a new cursor, or every 30 s to notice a revoked token: revocation is
            // documented as immediate, so an open stream must not outlive its token.
            loop {
                tokio::select! {
                    r = rx.changed() => {
                        if r.is_err() {
                            return None;
                        }
                        break;
                    }
                    () = tokio::time::sleep(STREAM_RECHECK) => {
                        if !token_alive(&app, token_id).await {
                            return None;
                        }
                    }
                }
            }
            if !token_alive(&app, token_id).await {
                return None;
            }
        }
        let cursor = *rx.borrow_and_update();
        let ev = Event::default()
            .event("ops-available")
            .id(cursor.to_string())
            .data(json!({ "cursor": cursor }).to_string());
        Some((Ok::<_, Infallible>(ev), (rx, true, app, permit)))
    })
    .take_until(async move {
        let _ = shutdown.wait_for(|s| *s).await;
    });
    Ok(Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    ))
}

/// How often an idle stream re-checks that its token still exists and is not revoked.
const STREAM_RECHECK: Duration = Duration::from_secs(30);

async fn token_alive<D: ServerApp>(app: &AppState<D>, token_id: i64) -> bool {
    // a transient store error must not drop healthy streams
    app.blocking(move |i| Ok(i.store().token_active(token_id)?))
        .await
        .unwrap_or(true)
}

// ---- tokens ------------------------------------------------------------------

/// List tokens (admin).
#[utoipa::path(get, path = "/api/v1/tokens", tag = "admin", security(("bearer" = [])),
    responses((status = 200, body = Vec<TokenInfo>),
              (status = 403, body = Problem, content_type = "application/problem+json")))]
pub async fn tokens_list<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
) -> ApiResult<Json<Vec<TokenInfo>>> {
    auth.require(Scope::Admin)?;
    app.blocking(|i| {
        Ok(Json(
            i.store()
                .list_tokens()?
                .into_iter()
                .map(token_info)
                .collect(),
        ))
    })
    .await
}

/// Create a token (admin). The secret is returned once.
#[utoipa::path(post, path = "/api/v1/tokens", tag = "admin", security(("bearer" = [])),
    request_body = TokenCreate,
    responses((status = 201, body = TokenCreated),
              (status = 403, body = Problem, content_type = "application/problem+json")))]
pub async fn tokens_create<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<TokenCreated>)> {
    auth.require(Scope::Admin)?;
    require_human(&auth, "mint tokens")?;
    let req: TokenCreate = serde_json::from_value(parse_body(&body)?)
        .map_err(|e| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_input", e.to_string()))?;
    let name = req.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_value",
            "name must be 1-80 characters",
        ));
    }
    let secret = generate_token(D::TOKEN_PREFIX);
    let hash = hash_token(&secret);
    let now = app.now();
    let scope = req.scope;
    let rec = app
        .blocking(move |i| Ok(i.store().create_token(&name, scope, &hash, now)?))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(TokenCreated {
            info: token_info(rec),
            token: secret,
        }),
    ))
}

// ---- pairing -----------------------------------------------------------------

/// Pairing codes younger than this and unused: more than this is refused (stops a loop from filling the table).
const MAX_ACTIVE_PAIRINGS: i64 = 20;
/// Default and write-scope maximum lifetime of a pairing code.
pub const PAIR_TTL_DEFAULT_S: u32 = 300;
/// Maximum lifetime an admin may request.
pub const PAIR_TTL_ADMIN_MAX_S: u32 = 86_400;

/// Create a one-time pairing code (write or admin).
#[utoipa::path(post, path = "/api/v1/pair", tag = "pairing", security(("bearer" = [])),
    request_body(content = PairCreate, description = "Optional; an empty body means the default 5 minutes"),
    responses((status = 201, body = PairCreated),
              (status = 403, body = Problem, content_type = "application/problem+json"),
              (status = 429, body = Problem, content_type = "application/problem+json")))]
pub async fn pair_create<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<PairCreated>)> {
    auth.require(Scope::Write)?;
    // a code turns into a token that can commit: only a person who may commit can hand one out
    require_human(&auth, "create a pairing code")?;
    if !auth.can_commit {
        return Err(ApiError::forbidden(
            "this token may not commit, so it may not pair a device that can",
        ));
    }
    let req: PairCreate = if body.iter().all(u8::is_ascii_whitespace) {
        PairCreate::default()
    } else {
        serde_json::from_value(parse_body(&body)?).map_err(|e| {
            ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_input", e.to_string())
        })?
    };
    let max = if auth.scope >= Scope::Admin {
        PAIR_TTL_ADMIN_MAX_S
    } else {
        PAIR_TTL_DEFAULT_S
    };
    let ttl = req.ttl_seconds.unwrap_or(PAIR_TTL_DEFAULT_S);
    if ttl == 0 || ttl > max {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_value",
            format!("ttl_seconds must be between 1 and {max} for this token"),
        ));
    }
    let code = generate_pairing_code();
    let hash = hash_token(&code);
    let now = app.now();
    let expires_at = now + i64::from(ttl) * 1000;
    let by = auth.token_id;
    app.blocking(move |i| {
        if i.store().pairing_active(now)? >= MAX_ACTIVE_PAIRINGS {
            return Err(ApiError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                "too many unused pairing codes; wait for them to expire",
            ));
        }
        i.store().create_pairing(&hash, by, now, expires_at)?;
        Ok(())
    })
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(PairCreated {
            path: format!("/#pair={code}"),
            code,
            expires_at,
            ttl_seconds: ttl,
        }),
    ))
}

/// Exchange a pairing code for a `write` token. No authentication: the code is the credential.
/// Failed attempts are limited per client address like failed bearer authentications.
#[utoipa::path(post, path = "/api/v1/pair/claim", tag = "pairing",
    request_body = PairClaim,
    responses((status = 200, body = PairClaimed),
              (status = 401, body = Problem, content_type = "application/problem+json"),
              (status = 429, body = Problem, content_type = "application/problem+json")))]
pub async fn pair_claim<D: ServerApp>(
    State(app): State<AppState<D>>,
    req: axum::extract::Request,
) -> ApiResult<Json<PairClaimed>> {
    let peer = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|c| c.0.ip());
    let ip = crate::guard::client_ip(peer, req.headers());
    let body = axum::body::to_bytes(req.into_body(), 4096)
        .await
        .map_err(|_| {
            ApiError::bad_request("invalid_body", "request body too large or unreadable")
        })?;
    let now = app.now();
    if let Err(wait) = app.0.pair_guard.check(ip, now) {
        let mut e = ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            format!("too many wrong pairing codes, retry in {wait}s"),
        );
        if let Ok(v) = axum::http::HeaderValue::from_str(&wait.to_string()) {
            e.headers.push((axum::http::header::RETRY_AFTER, v));
        }
        return Err(e);
    }
    let req: PairClaim = serde_json::from_value(parse_body(&body)?)
        .map_err(|e| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_input", e.to_string()))?;
    let name = req
        .device_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("paired device")
        .to_owned();
    if name.chars().count() > 80 {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_value",
            "device_name must be 1-80 characters",
        ));
    }
    // Case, spaces and dashes do not matter when a code is typed.
    let code: String = req
        .code
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let secret = generate_token(D::TOKEN_PREFIX);
    let (code_hash, token_hash) = (hash_token(&code), hash_token(&secret));
    let rec = app
        .blocking(move |i| {
            if code.len() != 16 {
                return Ok(None);
            }
            // validate the creator BEFORE consuming the code: a refused claim must leave it usable
            let Some(by) = i.store().pairing_creator(&code_hash, now)? else {
                return Ok(None);
            };
            // the new device never has more than the token that paired it: scope, commit right and entity limit are
            // inherited, and the token expires when the app says so. Creator 0 is the operator (`pair` on the
            // command line, who owns the data directory): a person with write scope, commit right, no entity limit.
            let (scope, entities) = if by == 0 {
                (Scope::Write, Vec::new())
            } else {
                let parent = i.store().token_by_id(by)?;
                let Some(p) = parent.filter(|p| {
                    p.revoked_at.is_none()
                        && p.expires_at.is_none_or(|e| e > now)
                        && p.kind == kit_registry::CallerKind::Human
                        && p.can_commit
                }) else {
                    return Ok(None);
                };
                (Scope::Write.min(p.scope), p.entities)
            };
            // consume it now; a concurrent claim that won the race leaves nothing for us
            if i.store().claim_pairing_by(&code_hash, now)?.is_none() {
                return Ok(None);
            }
            let mut t =
                kit_store::NewToken::human(&format!("{name} (paired)"), scope, &token_hash, now);
            t.entities = entities;
            t.expires_at = D::PAIRED_TOKEN_TTL_MS.map(|ms| now + ms);
            Ok(Some(i.store().create_token_with(&t)?))
        })
        .await?;
    let Some(rec) = rec else {
        app.0.pair_guard.record_failure(ip, now);
        return Err(ApiError::unauthorized(
            "invalid_pairing_code",
            "this pairing code is unknown, expired or already used",
        ));
    };
    Ok(Json(PairClaimed {
        token: secret,
        token_id: rec.id,
        scope: rec.scope,
        expires_at: rec.expires_at,
    }))
}

/// Fail with 403 unless the caller is a person (not an agent or an integration).
fn require_human(auth: &AuthInfo, what: &str) -> ApiResult<()> {
    if auth.kind == kit_registry::CallerKind::Human {
        Ok(())
    } else {
        Err(ApiError::forbidden(format!(
            "only a person (a human token) may {what}"
        )))
    }
}

/// `POST /api/v1/commit-grant` response.
#[derive(Debug, Serialize, ToSchema)]
pub struct CommitGrant {
    /// A short lived token with commit rights (shown once).
    pub token: String,
    /// Row id of the token (revocable).
    pub token_id: i64,
    /// When it stops working (ms since the epoch).
    pub expires_at: i64,
}

/// Mint a short lived token with commit rights from a long lived device token (human, may commit). The grant has
/// the same scope and entity limit, expires in minutes, and when the request comes from a known client address it is
/// bound to it. A browser keeps the long lived token for reading and drafting and asks for a grant only to confirm.
#[utoipa::path(post, path = "/api/v1/commit-grant", tag = "pairing", security(("bearer" = [])),
    responses((status = 201, body = CommitGrant),
              (status = 403, body = Problem, content_type = "application/problem+json")))]
pub async fn commit_grant<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
    req: axum::extract::Request,
) -> ApiResult<(StatusCode, Json<CommitGrant>)> {
    auth.require(Scope::Write)?;
    require_human(&auth, "ask for a commit grant")?;
    if !auth.can_commit {
        return Err(ApiError::forbidden("this token may not commit"));
    }
    let peer = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|c| c.0.ip());
    let ip = crate::guard::client_ip(peer, req.headers());
    let now = app.now();
    let expires_at = now + D::COMMIT_GRANT_TTL_MS;
    let secret = generate_token(D::TOKEN_PREFIX);
    let hash = hash_token(&secret);
    let (scope, entities, name) = (
        auth.scope.min(Scope::Write),
        auth.entities
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        format!("commit grant of #{}", auth.token_id),
    );
    let rec = app
        .blocking(move |i| {
            let mut t = kit_store::NewToken::human(&name, scope, &hash, now);
            t.entities = entities;
            t.expires_at = Some(expires_at);
            // a loopback address is the reverse proxy, not the device: binding to it would mean nothing
            if !ip.is_loopback() {
                t.ip_allowlist = vec![ip.to_string()];
            }
            Ok(i.store().create_token_with(&t)?)
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(CommitGrant {
            token: secret,
            token_id: rec.id,
            expires_at,
        }),
    ))
}

/// A device (a token that is not the bootstrap or an administrator) as listed to a person.
#[derive(Debug, Serialize, ToSchema)]
pub struct DeviceInfo {
    /// Token id (for revocation).
    pub id: i64,
    /// Label.
    pub name: String,
    /// `human`, `agent` or `integration`.
    pub kind: String,
    /// Scope.
    pub scope: Scope,
    /// May commit.
    pub can_commit: bool,
    /// Creation time (ms).
    pub created_at: i64,
    /// Last use (ms).
    pub last_used_at: Option<i64>,
    /// Expiry (ms), if any.
    pub expires_at: Option<i64>,
    /// Revocation time (ms), if revoked.
    pub revoked_at: Option<i64>,
    /// This is the token that made the request.
    pub current: bool,
}

/// List the devices and tokens below administrator level (a person with a paired device, write scope).
#[utoipa::path(get, path = "/api/v1/devices", tag = "pairing", security(("bearer" = [])),
    responses((status = 200, body = Vec<DeviceInfo>),
              (status = 403, body = Problem, content_type = "application/problem+json")))]
pub async fn devices_list<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
) -> ApiResult<Json<Vec<DeviceInfo>>> {
    auth.require(Scope::Write)?;
    require_human(&auth, "list devices")?;
    let me = auth.token_id;
    app.blocking(move |i| {
        Ok(Json(
            i.store()
                .list_tokens()?
                .into_iter()
                .filter(|t| t.scope < Scope::Admin)
                .map(|t| DeviceInfo {
                    id: t.id,
                    name: t.name,
                    kind: t.kind.as_str().to_owned(),
                    scope: t.scope,
                    can_commit: t.can_commit,
                    created_at: t.created_at,
                    last_used_at: t.last_used_at,
                    expires_at: t.expires_at,
                    revoked_at: t.revoked_at,
                    current: t.id == me,
                })
                .collect(),
        ))
    })
    .await
}

/// Revoke a device or token below administrator level from the app ("sign out this phone"), the caller's own
/// included. Administrator tokens are revoked with `DELETE /api/v1/tokens/{id}`.
#[utoipa::path(delete, path = "/api/v1/devices/{id}", tag = "pairing", security(("bearer" = [])),
    params(("id" = i64, Path, description = "Token id")),
    responses((status = 200, description = "Revoked"),
              (status = 403, body = Problem, content_type = "application/problem+json"),
              (status = 404, body = Problem, content_type = "application/problem+json")))]
pub async fn devices_revoke<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    auth.require(Scope::Write)?;
    require_human(&auth, "revoke a device")?;
    let now = app.now();
    let done = app
        .blocking(move |i| match i.store().token_by_id(id)? {
            Some(t) if t.scope < Scope::Admin => Ok(i.store().revoke_token(id, now)?),
            Some(_) => Err(ApiError::forbidden(
                "an administrator token is revoked with an administrator token",
            )),
            None => Ok(false),
        })
        .await?;
    if done {
        Ok(Json(json!({"id": id, "revoked": true})))
    } else {
        Err(ApiError::not_found(format!("no active token with id {id}")))
    }
}

/// Revoke a token (admin).
#[utoipa::path(delete, path = "/api/v1/tokens/{id}", tag = "admin", security(("bearer" = [])),
    params(("id" = i64, Path, description = "Token id")),
    responses((status = 200, description = "Revoked"),
              (status = 404, body = Problem, content_type = "application/problem+json")))]
pub async fn tokens_revoke<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    auth.require(Scope::Admin)?;
    let now = app.now();
    let done = app
        .blocking(move |i| Ok(i.store().revoke_token(id, now)?))
        .await?;
    if done {
        Ok(Json(json!({"id": id, "revoked": true})))
    } else {
        Err(ApiError::not_found(format!("no active token with id {id}")))
    }
}

// ---- backup / export / import -------------------------------------------------

/// Write a backup now (admin).
#[utoipa::path(post, path = "/api/v1/admin/backup", tag = "admin", security(("bearer" = [])),
    responses((status = 200, body = BackupInfo),
              (status = 403, body = Problem, content_type = "application/problem+json")))]
pub async fn admin_backup<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
) -> ApiResult<Json<BackupInfo>> {
    auth.require(Scope::Admin)?;
    app.blocking(|i| backup::run_backup(i).map(Json)).await
}

/// Export every op (admin).
#[utoipa::path(get, path = "/api/v1/export", tag = "admin", security(("bearer" = [])),
    responses((status = 200, body = ExportDoc),
              (status = 403, body = Problem, content_type = "application/problem+json")))]
pub async fn export<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
) -> ApiResult<Json<Value>> {
    auth.require(Scope::Admin)?;
    let device = app.device().to_string();
    let now = app.now();
    app.blocking(move |i| Ok(Json(export_doc::<D>(i.store(), &device, now)?)))
        .await
}

/// Build the export document from a store.
pub fn export_doc<D: ServerApp>(
    store: &kit_store::Store,
    device: &str,
    now: i64,
) -> ApiResult<Value> {
    let all = store.all_ops::<Payload<D>>()?;
    let cursor = all.last().map_or(0, |o| o.seq);
    let ops: Vec<Value> = all
        .iter()
        .map(|o| serde_json::to_value(&o.op).unwrap_or(Value::Null))
        .collect();
    Ok(json!({
        "format": format!("{}-export", D::NAME),
        "version": 1,
        "exported_at": now,
        "device_id": device,
        "cursor": cursor,
        "op_count": ops.len(),
        "ops": ops,
    }))
}

/// Import ops from an export document (admin). Known ops are skipped.
#[utoipa::path(post, path = "/api/v1/import", tag = "admin", security(("bearer" = [])),
    request_body = ImportDoc,
    responses((status = 200, description = "Import report", body = IngestReport),
              (status = 403, body = Problem, content_type = "application/problem+json")))]
pub async fn import<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
    body: Bytes,
) -> ApiResult<Json<IngestReport>> {
    auth.require(Scope::Admin)?;
    let doc = parse_body(&body)?;
    let ops = match doc {
        Value::Array(a) => a,
        Value::Object(mut m) => match m.remove("ops") {
            Some(Value::Array(a)) => a,
            _ => {
                return Err(ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "bad_input",
                    "expected {\"ops\": [...]}",
                ));
            }
        },
        _ => {
            return Err(ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "bad_input",
                "expected {\"ops\": [...]}",
            ));
        }
    };
    Ok(Json(app.ingest(ops).await?))
}

/// Result of verifying the sealed hash chain.
#[derive(Debug, Serialize, ToSchema)]
pub struct ChainStatus {
    /// Whether every sealed op extends the chain.
    pub ok: bool,
    /// Number of sealed ops (chain length).
    pub len: u64,
    /// Hash of the last link (64 zeros when the chain is empty).
    pub head: String,
    /// What is wrong, when `ok` is false.
    pub error: Option<String>,
}

#[utoipa::path(get, path = "/api/v1/chain", tag = "sync", security(("bearer" = [])),
    responses((status = 200, body = ChainStatus),
              (status = 401, body = Problem, content_type = "application/problem+json")))]
/// Re-verify the sealed hash chain of the database from scratch (read scope).
pub async fn chain<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
) -> ApiResult<Json<ChainStatus>> {
    auth.require(Scope::Read)?;
    app.blocking(|i| {
        let r = i.store().verify_chain::<Payload<D>>();
        Ok(Json(match r {
            Ok(r) => ChainStatus {
                ok: true,
                len: r.len,
                head: r.head.hash,
                error: None,
            },
            Err(e) => ChainStatus {
                ok: false,
                len: 0,
                head: kit_oplog::GENESIS_HASH.to_owned(),
                error: Some(e.to_string()),
            },
        }))
    })
    .await
}

// ---- readiness and metrics ------------------------------------------------------

/// Readiness: the database answers and every extra check the app registered passes.
#[utoipa::path(get, path = "/readyz", tag = "meta",
    responses((status = 200, description = "Ready"), (status = 503, description = "Not ready")))]
pub async fn readyz<D: ServerApp>(State(app): State<AppState<D>>) -> Response {
    let db = app.blocking(|i| Ok(i.store().cursor()?)).await;
    let mut checks = vec![json!({
        "name": "database",
        "ok": db.is_ok(),
        "detail": db.as_ref().err().map(|e| e.detail.clone()),
    })];
    let mut ok = db.is_ok();
    for (name, f) in &app.0.options.ready_checks {
        let r = f(&app);
        ok &= r.is_ok();
        checks.push(json!({"name": name, "ok": r.is_ok(), "detail": r.err()}));
    }
    let status = if ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        status,
        Json(
            json!({"status": if ok { "ready" } else { "unavailable" }, "checks": checks,
                    "at_rest": app.0.at_rest()}),
        ),
    )
        .into_response()
}

/// Prometheus text exposition (admin).
#[utoipa::path(get, path = "/metrics", tag = "meta", security(("bearer" = [])),
    responses((status = 200, description = "Prometheus text", content_type = "text/plain"),
              (status = 403, body = Problem, content_type = "application/problem+json")))]
pub async fn metrics<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
) -> ApiResult<Response> {
    auth.require(Scope::Admin)?;
    let body = app.0.render_metrics();
    Ok((
        [(
            axum::http::header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        body,
    )
        .into_response())
}

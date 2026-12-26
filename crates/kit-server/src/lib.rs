//! # kit-server
//!
//! The generic backend of a kit app: REST (registry driven) with OpenAPI 3.1, MCP over streamable
//! HTTP, bearer-token auth with scopes, op-log sync endpoints with SSE, pairing links, Web Push, nightly
//! verified backups and the static web app. All behaviour comes from the app's command registry
//! ([`kit_registry`]) and its [`ServerApp`]; this crate only moves bytes.
//!
//! The security guards of Lilac's audit are built in: Host allow-list, Origin check on `/mcp`, body limits,
//! failed-auth limiter per client address, per-token rate limit, SSE stream caps, request body timeout,
//! header read timeout, strict CSP and security headers, `no-store` on API responses, problem+json errors.

#![allow(
    clippy::doc_markdown,
    clippy::needless_pass_by_value,
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::unused_async,
    clippy::unused_async_trait_impl
)]

pub mod api;
pub mod app;
pub mod auth;
pub mod backup;
pub mod cli;
pub mod config;
pub mod domain;
pub mod effects;
pub mod error;
pub mod guard;
pub mod jobs;
pub mod mcp;
pub mod metrics;
pub mod openapi;
pub mod options;
pub mod push;
pub mod push_api;
pub mod redact;
pub mod rest;
pub mod scheduler;
pub mod serve;
pub mod web;

pub use backup::{ArtifactEncryptor, RotationPolicy};
pub use domain::{Alias, LocalNow, McpPrompt, McpResource, Notification, Payload, ServerApp, Verb};
pub use domain::{EffectError, EffectFuture};
pub use kit_registry::SideEffect;
pub use options::{Budget, ServerBuilder, ServerOptions, TierBudgets};
pub use redact::Redactor;
pub use scheduler::Job;

use app::AppState;
use auth::AuthInfo;
use axum::Router;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use error::ApiError;
use std::sync::Arc;
use std::time::Duration;
use tower_governor::governor::GovernorConfigBuilder;
use tower_governor::key_extractor::KeyExtractor;
use tower_governor::{GovernorError, GovernorLayer};
use tower_http::compression::CompressionLayer;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::timeout::RequestBodyTimeoutLayer;
use tower_http::trace::TraceLayer;
use utoipa_scalar::Servable;

const KB: usize = 1024;
const MB: usize = 1024 * KB;
/// Body limit of ordinary requests.
pub const BODY_LIMIT: usize = MB;
/// Body limit of `sync/push`.
pub const PUSH_BODY_LIMIT: usize = 8 * MB;
/// Body limit of `import`.
pub const IMPORT_BODY_LIMIT: usize = 64 * MB;

const CSP_APP: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; \
img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; worker-src 'self'; manifest-src 'self'; \
object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'";
/// The API reference page (Scalar) needs an inline bootstrap script.
const CSP_DOCS: &str = "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; \
img-src 'self' data:; font-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'self'; frame-ancestors 'none'";

/// Rate limiting key: the authenticated token.
#[derive(Clone)]
struct TokenKey;

impl KeyExtractor for TokenKey {
    type Key = i64;

    fn extract<T>(&self, req: &axum::http::Request<T>) -> Result<i64, GovernorError> {
        req.extensions()
            .get::<AuthInfo>()
            .map(|a| a.token_id)
            .ok_or(GovernorError::UnableToExtractKey)
    }
}

fn governor_error(e: GovernorError) -> Response {
    match e {
        GovernorError::TooManyRequests { wait_time, .. } => {
            let mut err = ApiError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                format!("too many requests, retry in {wait_time}s"),
            );
            if let Ok(v) = HeaderValue::from_str(&wait_time.max(1).to_string()) {
                err.headers.push((header::RETRY_AFTER, v));
            }
            err.into_response()
        }
        _ => ApiError::internal(&"rate limiter could not identify the caller").into_response(),
    }
}

/// Reject requests whose `Host` is not allow-listed (`<PREFIX>_ALLOWED_HOSTS`, DNS rebinding) and,
/// on the MCP endpoint, requests whose `Origin` is neither this server nor a configured origin
/// (MCP streamable HTTP transport security: servers MUST validate `Origin`).
async fn host_origin_guard<D: ServerApp>(
    State(app): State<AppState<D>>,
    req: Request,
    next: Next,
) -> Response {
    let cfg = &app.0.config;
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok());
    let path = req.uri().path();
    if path != "/healthz" && path != "/readyz" && !guard::host_allowed(host, &cfg.allowed_hosts) {
        return ApiError::new(
            StatusCode::FORBIDDEN,
            "invalid_host",
            "this Host is not allowed (<PREFIX>_ALLOWED_HOSTS)",
        )
        .into_response();
    }
    if path == "/mcp"
        && let Some(origin) = req.headers().get(header::ORIGIN)
    {
        let ok = origin
            .to_str()
            .is_ok_and(|o| guard::origin_allowed(o, host, &cfg.cors_origins));
        if !ok {
            return ApiError::new(
                StatusCode::FORBIDDEN,
                "invalid_origin",
                "this Origin may not call the MCP endpoint",
            )
            .into_response();
        }
    }
    next.run(req).await
}

async fn security_headers(req: Request, next: Next) -> Response {
    let docs = req.uri().path().starts_with("/docs");
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    let set = |h: &mut axum::http::HeaderMap, k: &'static str, v: &'static str| {
        h.insert(HeaderName::from_static(k), HeaderValue::from_static(v));
    };
    set(h, "x-content-type-options", "nosniff");
    set(h, "referrer-policy", "no-referrer");
    set(h, "x-frame-options", "DENY");
    set(h, "cross-origin-opener-policy", "same-origin");
    set(h, "cross-origin-resource-policy", "same-origin");
    set(
        h,
        "permissions-policy",
        "camera=(), microphone=(), geolocation=(), payment=()",
    );
    set(
        h,
        "content-security-policy",
        if docs { CSP_DOCS } else { CSP_APP },
    );
    res
}

/// `Cache-Control: no-store` on API responses; turn bare 4xx responses of the
/// framework (404/405/413/415, extractor rejections) into problem+json.
async fn api_responses(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_owned();
    let mut res = next.run(req).await;
    let is_api = path.starts_with("/api/") || path == "/mcp" || path.starts_with("/mcp/");
    if !is_api {
        return res;
    }
    let ct = res
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    if res.status().is_client_error() && !ct.contains("json") {
        let status = res.status();
        let code = match status {
            StatusCode::NOT_FOUND => "not_found",
            StatusCode::METHOD_NOT_ALLOWED => "method_not_allowed",
            StatusCode::PAYLOAD_TOO_LARGE => "payload_too_large",
            StatusCode::UNSUPPORTED_MEDIA_TYPE => "unsupported_media_type",
            _ => "bad_request",
        };
        let allow = res.headers().get(header::ALLOW).cloned();
        // keep the framework's own explanation (extractor and MCP transport errors say why)
        let text = axum::body::to_bytes(res.into_body(), 2048)
            .await
            .ok()
            .and_then(|b| String::from_utf8(b.to_vec()).ok())
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty());
        let detail = text.unwrap_or_else(|| {
            status
                .canonical_reason()
                .unwrap_or("request rejected")
                .to_owned()
        });
        let mut err = ApiError::new(status, code, detail).into_response();
        if let Some(allow) = allow {
            err.headers_mut().insert(header::ALLOW, allow);
        }
        res = err;
    }
    if !ct.contains("event-stream") {
        res.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    res
}

/// Origins that are always allowed: the native app's own web view (Tauri serves the bundled web app from
/// `tauri://localhost` on iOS, macOS and Linux). It can only be loaded by the app itself and every request still
/// needs a token, so listing it costs nothing, and without it the app could never reach a server whose operator did
/// not know to list it (every request fails with "Load failed").
const NATIVE_APP_ORIGINS: [&str; 1] = ["tauri://localhost"];

fn cors_layer(origins: &[String]) -> Option<CorsLayer> {
    let list: Vec<HeaderValue> = origins
        .iter()
        .map(|o| o.trim())
        .chain(NATIVE_APP_ORIGINS)
        .filter(|o| !o.is_empty())
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();
    if list.is_empty() {
        return None;
    }
    Some(
        CorsLayer::new()
            .allow_origin(AllowOrigin::list(list))
            .allow_methods([
                Method::GET,
                Method::POST,
                Method::PUT,
                Method::PATCH,
                Method::DELETE,
                Method::OPTIONS,
            ])
            .allow_headers([
                header::AUTHORIZATION,
                header::CONTENT_TYPE,
                HeaderName::from_static("idempotency-key"),
                HeaderName::from_static("mcp-protocol-version"),
                HeaderName::from_static("mcp-session-id"),
            ])
            .expose_headers([header::RETRY_AFTER])
            .max_age(Duration::from_secs(600)),
    )
}

/// Build the complete router (REST, MCP, docs, static web) for an [`AppState<D>`].
pub fn build_router<D: ServerApp>(app: AppState<D>) -> Router {
    build_router_with(app, None)
}

/// [`build_router`] with the app's compiled-in web files (see [`web::Assets::from_rust_embed`]).
pub fn build_router_with<D: ServerApp>(
    app: AppState<D>,
    embedded: Option<web::EmbeddedGet>,
) -> Router {
    let cfg = app.0.config.clone();
    let spec = Arc::new(openapi::build::<D>(&app.0.catalog));

    // Rate limiting per token: sits inside the auth layer so the token id is known.
    let governor = GovernorConfigBuilder::default()
        .per_second(cfg.rate_per_second.max(1))
        .burst_size(cfg.rate_burst.max(1))
        .key_extractor(TokenKey)
        .finish()
        .map(|c| GovernorLayer::new(c).error_handler(governor_error));

    let mut api_routes = Router::new()
        .route("/api/v1/meta", get(api::meta))
        .route("/api/v1/sync/pull", get(api::sync_pull))
        .route("/api/v1/sync/events", get(api::sync_events))
        .route(
            "/api/v1/tokens",
            get(api::tokens_list).post(api::tokens_create),
        )
        .route("/api/v1/tokens/{id}", delete(api::tokens_revoke))
        .route("/api/v1/pair", post(api::pair_create))
        .route("/api/v1/commit-grant", post(api::commit_grant))
        .route("/api/v1/devices", get(api::devices_list))
        .route("/api/v1/devices/{id}", delete(api::devices_revoke))
        .route("/api/v1/admin/backup", post(api::admin_backup))
        .route("/api/v1/export", get(api::export))
        .route("/api/v1/push/config", get(push_api::config))
        .route(
            "/api/v1/push/subscription",
            get(push_api::subscription).put(push_api::subscribe),
        )
        .route("/api/v1/push/unsubscribe", post(push_api::unsubscribe))
        .route("/api/v1/push/prefs", put(push_api::set_prefs))
        .route("/api/v1/push/test", post(push_api::test))
        .route("/api/v1/push/due", get(push_api::due))
        .route("/api/v1/chain", get(api::chain))
        .route("/metrics", get(api::metrics))
        .nest("/api/v1", rest::router())
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .merge(
            Router::new()
                .route("/api/v1/sync/push", post(api::sync_push))
                .layer(DefaultBodyLimit::max(PUSH_BODY_LIMIT)),
        )
        .merge(
            Router::new()
                .route("/api/v1/import", post(api::import))
                .layer(DefaultBodyLimit::max(IMPORT_BODY_LIMIT)),
        )
        .merge(
            Router::new()
                .route_service("/mcp", mcp::service(app.clone()))
                .layer(DefaultBodyLimit::max(BODY_LIMIT)),
        );
    if let Some(f) = app.0.options.authed_routes {
        api_routes = api_routes.merge(f());
    }
    if let Some(g) = governor {
        api_routes = api_routes.layer(g);
    }
    let api_routes = api_routes
        .layer(middleware::from_fn_with_state(
            app.clone(),
            auth::require_auth,
        ))
        .with_state(app.clone());

    let spec_for_route = spec.clone();
    let embedded = embedded.or(app.0.options.embedded);
    let public_extra: Router = app
        .0
        .options
        .public_routes
        .map_or_else(Router::new, |f| f().with_state(app.clone()));
    let assets = Arc::new(web::Assets::from_dir(cfg.web_dir.as_deref(), embedded));
    let mut router = Router::new()
        .route("/healthz", get(api::healthz))
        .route("/readyz", get(api::readyz))
        // The pairing code is the credential: no bearer, its own failed-attempt limiter.
        .route(
            "/api/v1/pair/claim",
            post(api::pair_claim).layer(DefaultBodyLimit::max(4 * KB)),
        )
        .route(
            "/api/v1/openapi.json",
            get(move || {
                let s = spec_for_route.clone();
                async move { axum::Json(s.as_ref().clone()) }
            }),
        )
        .with_state(app.clone())
        .merge(public_extra)
        .merge(utoipa_scalar::Scalar::with_url(
            "/docs",
            spec.as_ref().clone(),
        ))
        .merge(api_routes)
        .fallback(move |req: Request| {
            let a = assets.clone();
            async move { web::serve(a, req).await }
        })
        .layer(middleware::from_fn_with_state(
            app.clone(),
            host_origin_guard,
        ))
        .layer(middleware::from_fn(api_responses))
        // A client that stops sending its body for 30 s is cut off (slow-loris on uploads).
        .layer(RequestBodyTimeoutLayer::new(Duration::from_secs(30)))
        .layer(CompressionLayer::new());
    if let Some(cors) = cors_layer(&cfg.cors_origins) {
        router = router.layer(cors);
    }
    router
        .layer(middleware::from_fn(security_headers))
        .layer(TraceLayer::new_for_http())
}

/// Idempotency records kept at most (the 24 h TTL alone does not bound the table).
pub const IDEMPOTENCY_MAX_ROWS: usize = 50_000;

/// Poll the database for ops written by another process (CLI import, restore tooling).
pub fn spawn_reconciler<D: ServerApp>(app: AppState<D>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut shutdown = app.shutdown_signal();
        let mut ticks = 0_u64;
        loop {
            tokio::select! {
                () = tokio::time::sleep(Duration::from_secs(2)) => {}
                _ = shutdown.wait_for(|s| *s) => return,
            }
            ticks += 1;
            if ticks.is_multiple_of(30) {
                // once a minute: expired idempotency records out, table capped
                let now = app.now();
                let _ = app
                    .blocking(move |i| {
                        i.store().purge_idempotency(now)?;
                        i.store().trim_idempotency(IDEMPOTENCY_MAX_ROWS)?;
                        i.store().purge_pairing(now)?;
                        Ok(())
                    })
                    .await;
            }
            let before = app.cursor();
            let seen = app
                .blocking(|i| Ok(i.store().cursor()?))
                .await
                .unwrap_or(before);
            if seen != before
                && let Err(e) = app.catch_up().await
            {
                tracing::error!(error = %e, "could not pick up external changes");
            }
        }
    })
}

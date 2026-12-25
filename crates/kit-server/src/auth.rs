//! Bearer-token authentication and scope checks.

use crate::app::AppState;
use crate::domain::ServerApp;
use crate::error::{ApiError, ApiResult};
use crate::guard::client_ip;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::Response;
use kit_registry::Scope;
use kit_store::tokens::hash_token;
use std::net::SocketAddr;

/// How often `last_used_at` is refreshed at most.
const TOUCH_INTERVAL_MS: i64 = 60_000;

/// The authenticated caller, stored in request extensions.
#[derive(Debug, Clone)]
pub struct AuthInfo {
    /// Row id of the token.
    pub token_id: i64,
    /// Token label.
    pub name: String,
    /// Granted scope.
    pub scope: Scope,
}

impl AuthInfo {
    /// Fail with 403 unless the token has at least `needed`.
    pub fn require(&self, needed: Scope) -> ApiResult<()> {
        if self.scope >= needed {
            Ok(())
        } else {
            Err(ApiError::forbidden(format!(
                "this token has scope `{}` but `{}` is required",
                self.scope.as_str(),
                needed.as_str()
            )))
        }
    }
}

/// Extract the secret from `Authorization: Bearer <secret>` (scheme is case-insensitive).
pub fn bearer(headers: &axum::http::HeaderMap) -> Option<&str> {
    let v = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, rest) = v.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then_some(rest.trim())
        .filter(|s| !s.is_empty())
}

/// Resolve a presented secret to a live token.
pub async fn authenticate<D: ServerApp>(app: &AppState<D>, secret: &str) -> ApiResult<AuthInfo> {
    if !secret.starts_with(D::TOKEN_PREFIX) && secret.len() < 32 {
        // cheap rejection of obvious garbage; real tokens are 56 chars
        return Err(ApiError::unauthorized(
            "invalid_token",
            "invalid or revoked token",
        ));
    }
    let hash = hash_token(secret);
    let now = app.now();
    let store = app.clone();
    let found = tokio::task::spawn_blocking(move || {
        let rec = store.store().find_token(&hash)?;
        if let Some(r) = &rec
            && r.revoked_at.is_none()
        {
            store.store().touch_token(r.id, now, TOUCH_INTERVAL_MS)?;
        }
        Ok::<_, kit_store::Error>(rec)
    })
    .await
    .map_err(|e| ApiError::internal(&e))??;
    match found {
        Some(t) if t.revoked_at.is_none() => Ok(AuthInfo {
            token_id: t.id,
            name: t.name,
            scope: t.scope,
        }),
        _ => Err(ApiError::unauthorized(
            "invalid_token",
            "invalid or revoked token",
        )),
    }
}

/// Axum middleware: require a valid bearer token and attach [`AuthInfo`].
///
/// Failed attempts are counted per client address (see [`crate::guard::AuthGuard`]); an address
/// over the limit is answered `429` before any token is looked up.
pub async fn require_auth<D: ServerApp>(
    State(app): State<AppState<D>>,
    mut req: Request,
    next: Next,
) -> Response {
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip());
    let ip = client_ip(peer, req.headers());
    let now = app.now();
    if let Err(wait) = app.0.auth_guard.check(ip, now) {
        let mut e = ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            format!("too many failed authentication attempts, retry in {wait}s"),
        );
        if let Ok(v) = HeaderValue::from_str(&wait.to_string()) {
            e.headers.push((header::RETRY_AFTER, v));
        }
        return e.into_response_();
    }
    let Some(secret) = bearer(req.headers()).map(str::to_owned) else {
        app.0.auth_guard.record_failure(ip, now);
        return ApiError::unauthorized("unauthorized", "missing bearer token").into_response_();
    };
    match authenticate(&app, &secret).await {
        Ok(info) => {
            req.extensions_mut().insert(info);
            next.run(req).await
        }
        Err(e) => {
            if e.status == StatusCode::UNAUTHORIZED {
                app.0.auth_guard.record_failure(ip, now);
            }
            e.into_response_()
        }
    }
}

trait IntoResponseExt {
    fn into_response_(self) -> Response;
}
impl IntoResponseExt for ApiError {
    fn into_response_(self) -> Response {
        axum::response::IntoResponse::into_response(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderMap, HeaderValue};

    #[test]
    fn bearer_parsing() {
        let mut h = HeaderMap::new();
        assert_eq!(bearer(&h), None);
        h.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer abc"),
        );
        assert_eq!(bearer(&h), Some("abc"));
        h.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("bearer  abc "),
        );
        assert_eq!(bearer(&h), Some("abc"));
        h.insert(header::AUTHORIZATION, HeaderValue::from_static("Basic abc"));
        assert_eq!(bearer(&h), None);
        h.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearer"));
        assert_eq!(bearer(&h), None);
    }

    #[test]
    fn scope_order() {
        let a = AuthInfo {
            token_id: 1,
            name: "t".into(),
            scope: Scope::Write,
        };
        assert!(a.require(Scope::Read).is_ok());
        assert!(a.require(Scope::Write).is_ok());
        assert_eq!(a.require(Scope::Admin).unwrap_err().status, 403);
    }
}

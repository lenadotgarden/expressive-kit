//! Bearer-token authentication and scope checks.

use crate::app::AppState;
use crate::domain::ServerApp;
use crate::error::{ApiError, ApiResult};
use crate::guard::client_ip;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::Response;
use kit_hlc::Id;
use kit_registry::{Caller, CallerKind, ExecOpts, Scope};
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
    /// Human, agent or integration.
    pub kind: CallerKind,
    /// May run commit tier commands.
    pub can_commit: bool,
    /// Entities the token is limited to (empty = all).
    pub entities: Vec<Id>,
    /// Integration capabilities.
    pub capabilities: Vec<String>,
}

impl AuthInfo {
    /// A human who may commit, no restrictions (what every token was before the token model grew, and what
    /// tests and the CLI use).
    pub fn new(token_id: i64, name: &str, scope: Scope) -> Self {
        AuthInfo {
            token_id,
            name: name.to_owned(),
            scope,
            kind: CallerKind::Human,
            can_commit: true,
            entities: Vec::new(),
            capabilities: Vec::new(),
        }
    }

    /// The registry's view of this caller for one call.
    pub fn caller(&self, opts: ExecOpts) -> Caller {
        Caller {
            kind: self.kind,
            scope: self.scope,
            can_commit: self.can_commit,
            entities: self.entities.clone(),
            capabilities: self.capabilities.clone(),
            opts,
        }
    }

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
    authenticate_with_allowlist(app, secret)
        .await
        .map(|(a, _)| a)
}

/// [`authenticate`] that also returns the token's address allow-list (for the middleware).
pub async fn authenticate_with_allowlist<D: ServerApp>(
    app: &AppState<D>,
    secret: &str,
) -> ApiResult<(AuthInfo, Vec<String>)> {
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
        Some(t) if t.revoked_at.is_none() && t.expires_at.is_none_or(|e| e > now) => Ok((
            AuthInfo {
                token_id: t.id,
                name: t.name,
                scope: t.scope,
                kind: t.kind,
                can_commit: t.can_commit,
                entities: t.entities.iter().filter_map(|e| e.parse().ok()).collect(),
                capabilities: t.capabilities,
            },
            t.ip_allowlist,
        )),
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
    // Over the failure budget an address is refused, unless the request carries a token that is valid: the owner's
    // device must not be locked out by someone else's bad guesses from the same address (behind a proxy every client
    // shares one). Valid tokens do not count as failures, and a refused guess costs one hash lookup.
    let blocked = app.0.auth_guard.check(ip, now).err();
    let Some(secret) = bearer(req.headers()).map(str::to_owned) else {
        if let Some(wait) = blocked {
            return rate_limited_response(wait);
        }
        app.0.auth_guard.record_failure(ip, now);
        return ApiError::unauthorized("unauthorized", "missing bearer token").into_response_();
    };
    match authenticate_with_allowlist(&app, &secret).await {
        Ok((info, allow)) => {
            if !allow.is_empty() && !ip_allowed(ip, &allow) {
                return ApiError::new(
                    StatusCode::FORBIDDEN,
                    "ip_not_allowed",
                    "this token may not be used from this address",
                )
                .into_response_();
            }
            req.extensions_mut().insert(info);
            next.run(req).await
        }
        Err(e) => {
            if let Some(wait) = blocked {
                return rate_limited_response(wait);
            }
            if e.status == StatusCode::UNAUTHORIZED {
                app.0.auth_guard.record_failure(ip, now);
            }
            e.into_response_()
        }
    }
}

fn rate_limited_response(wait: u64) -> Response {
    let mut e = ApiError::new(
        StatusCode::TOO_MANY_REQUESTS,
        "rate_limited",
        format!("too many failed authentication attempts, retry in {wait}s"),
    );
    if let Ok(v) = HeaderValue::from_str(&wait.to_string()) {
        e.headers.push((header::RETRY_AFTER, v));
    }
    e.into_response_()
}

/// Whether `ip` matches one of the allow-list entries (exact addresses or CIDR blocks, v4 and v6).
pub fn ip_allowed(ip: std::net::IpAddr, allow: &[String]) -> bool {
    allow.iter().any(|entry| {
        let (net, bits) = match entry.split_once('/') {
            Some((n, b)) => (n, b.parse::<u32>().ok()),
            None => (entry.as_str(), None),
        };
        let Ok(net) = net.parse::<std::net::IpAddr>() else {
            return false;
        };
        match (ip, net) {
            (std::net::IpAddr::V4(a), std::net::IpAddr::V4(n)) => {
                let bits = bits.unwrap_or(32).min(32);
                let mask = if bits == 0 {
                    0
                } else {
                    u32::MAX << (32 - bits)
                };
                u32::from(a) & mask == u32::from(n) & mask
            }
            (std::net::IpAddr::V6(a), std::net::IpAddr::V6(n)) => {
                let bits = bits.unwrap_or(128).min(128);
                let mask = if bits == 0 {
                    0
                } else {
                    u128::MAX << (128 - bits)
                };
                u128::from(a) & mask == u128::from(n) & mask
            }
            _ => false,
        }
    })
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
    fn ip_allow_list_matches_addresses_and_blocks() {
        let l = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let ip = |s: &str| s.parse::<std::net::IpAddr>().unwrap();
        assert!(ip_allowed(ip("10.1.2.3"), &l(&["10.0.0.0/8"])));
        assert!(!ip_allowed(ip("11.1.2.3"), &l(&["10.0.0.0/8"])));
        assert!(ip_allowed(ip("127.0.0.1"), &l(&["127.0.0.1"])));
        assert!(!ip_allowed(ip("127.0.0.2"), &l(&["127.0.0.1"])));
        assert!(ip_allowed(ip("::1"), &l(&["::1"])));
        assert!(ip_allowed(ip("fd7a:115c::5"), &l(&["fd7a:115c::/32"])));
        assert!(!ip_allowed(ip("fd00::5"), &l(&["fd7a:115c::/32"])));
        assert!(
            !ip_allowed(ip("10.0.0.1"), &l(&["::1", "garbage", "10.0.0.0/x"])),
            "family mismatch and junk never match"
        );
        assert!(ip_allowed(ip("8.8.8.8"), &l(&["0.0.0.0/0"])));
    }

    #[test]
    fn scope_order() {
        let a = AuthInfo::new(1, "t", Scope::Write);
        assert!(a.require(Scope::Read).is_ok());
        assert!(a.require(Scope::Write).is_ok());
        assert_eq!(a.require(Scope::Admin).unwrap_err().status, 403);
    }
}

//! RFC 9457 problem+json errors.

use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use kit_oplog::CoreError;
use serde_json::json;
use std::sync::OnceLock;

static NAMESPACE: OnceLock<String> = OnceLock::new();

/// Set the app name used in problem types (`urn:<name>:problem:<code>`). Called once by the server at startup.
pub fn set_problem_namespace(name: &str) {
    set_problem_prefix(&format!("urn:{name}:problem:"));
}

/// Set the full prefix of problem types (`urn:tulip:problem:`). The first call wins for the process.
pub fn set_problem_prefix(prefix: &str) {
    let _ = NAMESPACE.set(prefix.to_owned());
}

/// An HTTP error rendered as `application/problem+json`.
///
/// `code` is the stable machine code (a core error code such as `bad_input`,
/// or a transport code such as `unauthorized`).
#[derive(Debug, Clone)]
pub struct ApiError {
    /// HTTP status.
    pub status: StatusCode,
    /// Stable machine code.
    pub code: String,
    /// Human readable explanation.
    pub detail: String,
    /// Extra response headers (`WWW-Authenticate`, `Retry-After`).
    pub headers: Vec<(HeaderName, HeaderValue)>,
}

impl ApiError {
    /// Build an error.
    pub fn new(status: StatusCode, code: &str, detail: impl Into<String>) -> Self {
        Self {
            status,
            code: code.to_owned(),
            detail: detail.into(),
            headers: Vec::new(),
        }
    }

    /// 401 with a `WWW-Authenticate` challenge.
    pub fn unauthorized(code: &str, detail: &str) -> Self {
        let mut e = Self::new(StatusCode::UNAUTHORIZED, code, detail);
        e.headers
            .push((header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer")));
        e
    }

    /// 403.
    pub fn forbidden(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, "forbidden", detail)
    }

    /// 400 for a malformed request (bad JSON, bad header).
    pub fn bad_request(code: &str, detail: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, detail)
    }

    /// 404.
    pub fn not_found(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", detail)
    }

    /// 500; the cause is logged, not leaked.
    pub fn internal(cause: &dyn std::fmt::Display) -> Self {
        tracing::error!(error = %cause, "internal error");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "internal server error",
        )
    }

    /// The problem document.
    pub fn body(&self) -> serde_json::Value {
        json!({
            "type": format!("{}{}", NAMESPACE.get().map_or("urn:kit:problem:", String::as_str), self.code),
            "title": self.status.canonical_reason().unwrap_or("Error"),
            "status": self.status.as_u16(),
            "detail": self.detail,
            "code": self.code,
        })
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}: {}", self.status.as_u16(), self.code, self.detail)
    }
}

impl std::error::Error for ApiError {}

impl From<CoreError> for ApiError {
    fn from(e: CoreError) -> Self {
        let status =
            StatusCode::from_u16(e.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        if status == StatusCode::INTERNAL_SERVER_ERROR {
            tracing::error!(error = %e, "core internal error");
        }
        Self::new(status, e.code(), e.to_string())
    }
}

impl From<kit_store::Error> for ApiError {
    fn from(e: kit_store::Error) -> Self {
        match e {
            kit_store::Error::Confirmation(c) => {
                let status = StatusCode::from_u16(
                    kit_oplog::error::builtin_status(c.code()).unwrap_or(409),
                )
                .unwrap_or(StatusCode::CONFLICT);
                Self::new(status, c.code(), c.to_string())
            }
            other => Self::internal(&other),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut res = (
            self.status,
            serde_json::to_vec(&self.body()).unwrap_or_default(),
        )
            .into_response();
        res.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        );
        for (k, v) in self.headers {
            res.headers_mut().insert(k, v);
        }
        res
    }
}

/// Result alias for handlers.
pub type ApiResult<T> = Result<T, ApiError>;

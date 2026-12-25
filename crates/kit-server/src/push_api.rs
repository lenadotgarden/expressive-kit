//! Web Push endpoints: VAPID public key, device subscriptions and preferences, test message, and the
//! `push/due` list for pollers that have no browser.

use crate::api::Problem;
use crate::app::AppState;
use crate::auth::AuthInfo;
use crate::domain::{Notification, ServerApp};
use crate::error::{ApiError, ApiResult};
use crate::push::{self, Delivery};
use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use base64ct::{Base64UrlUnpadded, Encoding};
use kit_registry::Scope;
use kit_store::PushSubscription;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

/// `GET /api/v1/push/config`.
#[derive(Debug, Serialize, ToSchema)]
pub struct PushConfig {
    /// Whether this server can send Web Push.
    pub enabled: bool,
    /// VAPID public key (base64url, uncompressed point): `applicationServerKey` of `pushManager.subscribe`.
    pub public_key: Option<String>,
}

/// Browser push keys.
#[derive(Debug, Deserialize, ToSchema)]
pub struct PushKeys {
    /// Receiver public key (base64url).
    pub p256dh: String,
    /// Receiver auth secret (base64url, 16 bytes).
    pub auth: String,
}

/// `PUT /api/v1/push/subscription` body.
#[derive(Debug, Deserialize, ToSchema)]
pub struct PushSubscribe {
    /// Push service URL.
    pub endpoint: String,
    /// Browser keys.
    pub keys: PushKeys,
    /// Human label of the device.
    pub label: Option<String>,
    /// Preferences (opaque to the kit, validated by the app).
    #[schema(value_type = Option<Object>)]
    pub prefs: Option<Value>,
}

/// A registered device.
#[derive(Debug, Serialize, ToSchema)]
pub struct PushDevice {
    /// Push service URL.
    pub endpoint: String,
    /// Label.
    pub label: String,
    /// Preferences.
    #[schema(value_type = Object)]
    pub prefs: Value,
    /// Last accepted delivery (ms).
    pub last_ok_at: Option<i64>,
}

/// Body naming a device.
#[derive(Debug, Deserialize, ToSchema)]
pub struct PushEndpoint {
    /// Push service URL.
    pub endpoint: String,
}

/// `PUT /api/v1/push/prefs` body.
#[derive(Debug, Deserialize, ToSchema)]
pub struct PushPrefsSet {
    /// Push service URL.
    pub endpoint: String,
    /// New preferences.
    #[schema(value_type = Object)]
    pub prefs: Value,
}

/// Result of the test message.
#[derive(Debug, Serialize, ToSchema)]
pub struct PushTested {
    /// `accepted`, `gone` or `failed`.
    pub result: String,
}

/// Notifications a poller should show now.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NotificationsDue {
    /// Local date.
    pub date: String,
    /// Local time `HH:MM`.
    pub time: String,
    /// The notifications that are due.
    pub items: Vec<Notification>,
}

#[derive(Debug, Deserialize)]
/// `DELETE /api/v1/push/subscription` query: which subscription to forget.
pub struct EndpointQuery {
    endpoint: String,
}

/// `GET /api/v1/push/due` query: the poller's own preferences as JSON text, optional.
#[derive(Debug, Deserialize, Default)]
pub struct DueQuery {
    prefs: Option<String>,
}

fn device(s: &PushSubscription) -> PushDevice {
    PushDevice {
        endpoint: s.endpoint.clone(),
        label: s.label.clone(),
        prefs: serde_json::from_str(&s.prefs).unwrap_or(Value::Null),
        last_ok_at: s.last_ok_at,
    }
}

fn enabled<D: ServerApp>(app: &AppState<D>) -> ApiResult<()> {
    if app.0.vapid.is_some() {
        Ok(())
    } else {
        Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "push_disabled",
            format!(
                "Web Push is off on this server ({}_NO_PUSH) or it has no VAPID key",
                D::ENV_PREFIX
            ),
        ))
    }
}

fn check_prefs<D: ServerApp>(prefs: &Value) -> ApiResult<Value> {
    D::validate_push_prefs(prefs).map_err(|m| ApiError::bad_request("invalid_value", m))
}

async fn owned<D: ServerApp>(
    app: &AppState<D>,
    auth: &AuthInfo,
    endpoint: String,
) -> ApiResult<PushSubscription> {
    let sub = app
        .blocking(move |i| Ok(i.store().push_get(&endpoint)?))
        .await?
        .ok_or_else(|| ApiError::not_found("no such push subscription"))?;
    if sub.token_id != auth.token_id && auth.scope < Scope::Admin {
        return Err(ApiError::not_found("no such push subscription"));
    }
    Ok(sub)
}

#[utoipa::path(get, path = "/api/v1/push/config", tag = "push", security(("bearer" = [])),
    responses((status = 200, body = PushConfig),
              (status = 403, body = Problem, content_type = "application/problem+json")))]
/// Whether push is available and the VAPID public key.
pub async fn config<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
) -> ApiResult<Json<PushConfig>> {
    auth.require(Scope::Read)?;
    Ok(Json(PushConfig {
        enabled: app.0.vapid.is_some(),
        public_key: app.0.vapid.as_ref().map(|v| v.public_key().to_owned()),
    }))
}

#[utoipa::path(put, path = "/api/v1/push/subscription", tag = "push", security(("bearer" = [])),
    request_body = PushSubscribe,
    responses((status = 200, body = PushDevice),
              (status = 400, body = Problem, content_type = "application/problem+json"),
              (status = 503, body = Problem, content_type = "application/problem+json")))]
/// Register or update this device.
pub async fn subscribe<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
    Json(req): Json<PushSubscribe>,
) -> ApiResult<Json<PushDevice>> {
    auth.require(Scope::Write)?;
    enabled(&app)?;
    push::check_endpoint(&req.endpoint, app.0.config.push_allow_any_endpoint)?;
    let key_ok = Base64UrlUnpadded::decode_vec(&req.keys.p256dh)
        .ok()
        .and_then(|b| p256::PublicKey::from_sec1_bytes(&b).ok())
        .is_some()
        && Base64UrlUnpadded::decode_vec(&req.keys.auth).is_ok_and(|b| b.len() == 16);
    if !key_ok {
        return Err(ApiError::bad_request(
            "invalid_keys",
            "keys.p256dh must be a P-256 public key and keys.auth 16 bytes, both base64url",
        ));
    }
    let label = req.label.unwrap_or_default().trim().to_owned();
    if label.chars().count() > 80 {
        return Err(ApiError::bad_request(
            "invalid_value",
            "label must be at most 80 characters",
        ));
    }
    let prefs = check_prefs::<D>(&req.prefs.unwrap_or_else(|| serde_json::json!({})))?;
    let prefs_json = serde_json::to_string(&prefs).map_err(|e| ApiError::internal(&e))?;
    let (now, token) = (app.now(), auth.token_id);
    let (endpoint, p256dh, authk) = (req.endpoint.clone(), req.keys.p256dh, req.keys.auth);
    // an endpoint that belongs to another (non-admin) token is not taken over
    if let Some(existing) = app
        .blocking({
            let e = endpoint.clone();
            move |i| Ok(i.store().push_get(&e)?)
        })
        .await?
        && existing.token_id != token
        && auth.scope < Scope::Admin
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "endpoint_taken",
            "this subscription belongs to another device",
        ));
    }
    let (e2, l2, p2) = (endpoint.clone(), label.clone(), prefs_json.clone());
    app.blocking(move |i| {
        i.store()
            .push_upsert(token, &e2, &p256dh, &authk, &l2, &p2, now)?;
        Ok(())
    })
    .await?;
    let sub = owned(&app, &auth, endpoint).await?;
    Ok(Json(device(&sub)))
}

#[utoipa::path(get, path = "/api/v1/push/subscription", tag = "push", security(("bearer" = [])),
    params(("endpoint" = String, Query, description = "Push service URL")),
    responses((status = 200, body = PushDevice),
              (status = 404, body = Problem, content_type = "application/problem+json")))]
/// Read this device's registration.
pub async fn subscription<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
    Query(q): Query<EndpointQuery>,
) -> ApiResult<Json<PushDevice>> {
    auth.require(Scope::Read)?;
    Ok(Json(device(&owned(&app, &auth, q.endpoint).await?)))
}

#[utoipa::path(post, path = "/api/v1/push/unsubscribe", tag = "push", security(("bearer" = [])),
    request_body = PushEndpoint,
    responses((status = 200, description = "Removed"),
              (status = 404, body = Problem, content_type = "application/problem+json")))]
/// Forget this device.
pub async fn unsubscribe<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
    Json(req): Json<PushEndpoint>,
) -> ApiResult<Json<serde_json::Value>> {
    auth.require(Scope::Write)?;
    let sub = owned(&app, &auth, req.endpoint).await?;
    let ep = sub.endpoint;
    app.blocking(move |i| Ok(i.store().push_delete(&ep)?))
        .await?;
    Ok(Json(serde_json::json!({"removed": true})))
}

#[utoipa::path(put, path = "/api/v1/push/prefs", tag = "push", security(("bearer" = [])),
    request_body = PushPrefsSet,
    responses((status = 200, body = PushDevice),
              (status = 400, body = Problem, content_type = "application/problem+json"),
              (status = 404, body = Problem, content_type = "application/problem+json")))]
/// Change this device's preferences.
pub async fn set_prefs<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
    Json(req): Json<PushPrefsSet>,
) -> ApiResult<Json<PushDevice>> {
    auth.require(Scope::Write)?;
    let sub = owned(&app, &auth, req.endpoint).await?;
    let prefs = check_prefs::<D>(&req.prefs)?;
    let json = serde_json::to_string(&prefs).map_err(|e| ApiError::internal(&e))?;
    let ep = sub.endpoint.clone();
    app.blocking(move |i| Ok(i.store().push_set_prefs(&ep, &json)?))
        .await?;
    Ok(Json(device(&owned(&app, &auth, sub.endpoint).await?)))
}

#[utoipa::path(post, path = "/api/v1/push/test", tag = "push", security(("bearer" = [])),
    request_body = PushEndpoint,
    responses((status = 200, body = PushTested),
              (status = 404, body = Problem, content_type = "application/problem+json")))]
/// Send a test notification to this device now.
pub async fn test<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
    Json(req): Json<PushEndpoint>,
) -> ApiResult<Json<PushTested>> {
    auth.require(Scope::Write)?;
    enabled(&app)?;
    let sub = owned(&app, &auth, req.endpoint).await?;
    let result = match push::send_test(&app, &sub).await {
        Delivery::Accepted => "accepted",
        Delivery::Gone => "gone",
        Delivery::Failed(_) => "failed",
    };
    Ok(Json(PushTested {
        result: result.into(),
    }))
}

#[utoipa::path(get, path = "/api/v1/push/due", tag = "push", security(("bearer" = [])),
    params(("prefs" = Option<String>, Query, description = "Preferences as JSON text (default: none)")),
    responses((status = 200, body = NotificationsDue),
              (status = 400, body = Problem, content_type = "application/problem+json")))]
/// Notifications whose time has come, composed for a poller without a browser.
pub async fn due<D: ServerApp>(
    State(app): State<AppState<D>>,
    axum::Extension(auth): axum::Extension<AuthInfo>,
    Query(q): Query<DueQuery>,
) -> ApiResult<Json<NotificationsDue>> {
    auth.require(Scope::Read)?;
    let prefs: Value = match q.prefs {
        Some(t) => serde_json::from_str(&t).map_err(|e| {
            ApiError::bad_request("invalid_json", format!("prefs is not JSON: {e}"))
        })?,
        None => serde_json::json!({}),
    };
    let prefs = check_prefs::<D>(&prefs)?;
    let (now, items) = push::due_now(&app, &prefs);
    Ok(Json(NotificationsDue {
        date: now.date,
        time: format!("{:02}:{:02}", now.minutes / 60, now.minutes % 60),
        items,
    }))
}

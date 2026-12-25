//! Web Push: VAPID identity, device subscriptions and the scheduler that sends notifications.
//!
//! * The VAPID key pair lives in `<data-dir>/vapid.key` (base64url, 32 bytes, mode 0600), created on first start.
//! * A device registers its `PushSubscription` (endpoint + keys) with opaque preferences (JSON, validated by
//!   `ServerApp::validate_push_prefs`).
//! * What to say and when is the domain's business: every scheduler pass calls `ServerApp::due_notifications`
//!   for each device and sends at most one message per device and notification id (`push_sent` marks, claimed
//!   before sending, released when the delivery fails). The app evaluates its state at send time, so nothing stale
//!   goes out.
//! * `GET /api/v1/push/due` returns the same notifications without any browser involved, for a poller.
//!
//! Delivery follows RFC 8030 (HTTP push), RFC 8291 (`aes128gcm` payload encryption, done by `web-push-native`) and
//! RFC 8292 (VAPID, the ES256 JWT is built here with `p256`).

use crate::app::AppState;
use crate::domain::ServerApp;
use crate::domain::{LocalNow, Notification};
use crate::error::{ApiError, ApiResult};
use base64ct::{Base64UrlUnpadded, Encoding};
use kit_store::PushSubscription;
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use serde_json::json;
use std::path::Path;
use std::time::Duration;

/// Consecutive failed deliveries after which a device is forgotten.
const MAX_FAILURES: i64 = 8;
/// Hosts of the push services of the browsers (suffix match). Anything else is refused unless
/// `<PREFIX>_PUSH_ALLOW_ANY_ENDPOINT` is set: the server must not be turned into a request cannon.
const PUSH_HOST_SUFFIXES: &[&str] = &[
    "fcm.googleapis.com",
    "push.services.mozilla.com",
    "push.apple.com",
    "notify.windows.com",
    "push.microsoft.com",
];

// ---- VAPID ---------------------------------------------------------------------------------------

/// The application server identity (RFC 8292).
pub struct Vapid {
    key: SigningKey,
    public: String,
}

impl std::fmt::Debug for Vapid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Vapid({})", self.public)
    }
}

impl Vapid {
    /// Load `<dir>/vapid.key`, creating it (random key, mode 0600) when missing.
    pub fn load_or_create(dir: &Path) -> anyhow::Result<Self> {
        use anyhow::Context;
        let path = dir.join("vapid.key");
        let secret = match std::fs::read_to_string(&path) {
            Ok(s) => {
                Base64UrlUnpadded::decode_vec(s.trim()).context("vapid.key is not base64url")?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let bytes = random_scalar()?;
                write_private(&path, &Base64UrlUnpadded::encode_string(&bytes))
                    .with_context(|| format!("writing {}", path.display()))?;
                tracing::info!(path = %path.display(), "VAPID key pair created");
                bytes.to_vec()
            }
            Err(e) => return Err(e).context("reading vapid.key"),
        };
        Self::from_secret(&secret)
    }

    /// Build from a raw 32-byte P-256 secret.
    pub fn from_secret(secret: &[u8]) -> anyhow::Result<Self> {
        let key = SigningKey::from_slice(secret)
            .map_err(|e| anyhow::anyhow!("invalid VAPID private key: {e}"))?;
        let point = key.verifying_key().to_sec1_point(false);
        Ok(Vapid {
            key,
            public: Base64UrlUnpadded::encode_string(point.as_bytes()),
        })
    }

    /// The public key (base64url, uncompressed point): `applicationServerKey` of `pushManager.subscribe`.
    pub fn public_key(&self) -> &str {
        &self.public
    }

    /// `Authorization` header value for a push service reached at `audience` (`https://host`).
    pub fn authorization(&self, audience: &str, contact: &str, now_s: i64) -> String {
        let header = Base64UrlUnpadded::encode_string(br#"{"typ":"JWT","alg":"ES256"}"#);
        let claims = json!({"aud": audience, "exp": now_s + 12 * 3600, "sub": contact});
        let claims = Base64UrlUnpadded::encode_string(claims.to_string().as_bytes());
        let signing_input = format!("{header}.{claims}");
        let sig: Signature = self.key.sign(signing_input.as_bytes());
        let sig = Base64UrlUnpadded::encode_string(&sig.to_bytes());
        format!("vapid t={signing_input}.{sig}, k={}", self.public)
    }
}

fn random_scalar() -> anyhow::Result<[u8; 32]> {
    use std::io::Read;
    let mut f = std::fs::File::open("/dev/urandom")?;
    loop {
        let mut b = [0_u8; 32];
        f.read_exact(&mut b)?;
        if SigningKey::from_slice(&b).is_ok() {
            return Ok(b);
        }
    }
}

fn write_private(path: &Path, contents: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(path)?;
    f.write_all(contents.as_bytes())
}

// ---- sending ------------------------------------------------------------------------------------------

/// Outcome of one delivery attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// The push service accepted it (2xx).
    Accepted,
    /// The subscription is gone (404 / 410): forget the device.
    Gone,
    /// Refused or unreachable for now (4xx other, 5xx, network): may be retried.
    Failed(u16),
}

/// Encrypt `message` for the device and POST it to its push service (blocking).
pub fn deliver(
    vapid: &Vapid,
    contact: &str,
    sub: &PushSubscription,
    message: &Notification,
    now_s: i64,
) -> Delivery {
    let build = || -> anyhow::Result<(String, String, Vec<u8>)> {
        let ua_public =
            p256::PublicKey::from_sec1_bytes(&Base64UrlUnpadded::decode_vec(&sub.p256dh)?)
                .map_err(|e| anyhow::anyhow!("bad p256dh: {e}"))?;
        let auth_bytes = Base64UrlUnpadded::decode_vec(&sub.auth)?;
        anyhow::ensure!(auth_bytes.len() == 16, "auth secret must be 16 bytes");
        let auth: web_push_native::Auth = auth_bytes.as_slice().try_into()?;
        let payload = serde_json::to_vec(&json!({
            "title": message.title, "body": message.body, "url": message.url,
            "kind": message.kind, "tag": message.id,
        }))?;
        let body = web_push_native::encrypt(payload, &ua_public, &auth)
            .map_err(|e| anyhow::anyhow!("encryption failed: {e}"))?;
        let uri: http::Uri = sub.endpoint.parse()?;
        let audience = format!(
            "{}://{}",
            uri.scheme_str().unwrap_or("https"),
            uri.authority().map_or("", http::uri::Authority::as_str)
        );
        Ok((
            sub.endpoint.clone(),
            vapid.authorization(&audience, contact, now_s),
            body,
        ))
    };
    let (url, authz, body) = match build() {
        Ok(x) => x,
        Err(e) => {
            tracing::warn!(error = %e, "could not build a push request");
            return Delivery::Failed(0);
        }
    };
    // rustls needs a process-wide crypto provider (ring); installing twice is harmless (Err = already set)
    #[allow(clippy::items_after_statements, deprecated)]
    {
        static PROVIDER: std::sync::Once = std::sync::Once::new();
        PROVIDER.call_once(|| {
            let _ = rustls::crypto::ring::default_provider().install_default();
        });
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
        .into();
    let res = agent
        .post(&url)
        .header("Authorization", &authz)
        .header("TTL", "43200")
        .header("Urgency", "normal")
        .header("Content-Encoding", "aes128gcm")
        .header("Content-Type", "application/octet-stream")
        .send(&body[..]);
    match res {
        Ok(r) => match r.status().as_u16() {
            200..=299 => Delivery::Accepted,
            404 | 410 => Delivery::Gone,
            s => Delivery::Failed(s),
        },
        Err(e) => {
            tracing::warn!(error = %e, "push request failed");
            Delivery::Failed(0)
        }
    }
}

/// Endpoint check at subscription time.
pub fn check_endpoint(endpoint: &str, allow_any: bool) -> ApiResult<()> {
    let bad = |m: &str| ApiError::bad_request("invalid_endpoint", m.to_owned());
    let uri: http::Uri = endpoint.parse().map_err(|_| bad("endpoint is not a URL"))?;
    let host = uri.host().ok_or_else(|| bad("endpoint has no host"))?;
    if endpoint.len() > 1024 {
        return Err(bad("endpoint is too long"));
    }
    if allow_any {
        return Ok(());
    }
    if uri.scheme_str() != Some("https") {
        return Err(bad("endpoint must be https"));
    }
    let ok = PUSH_HOST_SUFFIXES
        .iter()
        .any(|s| host == *s || host.ends_with(&format!(".{s}")));
    if ok {
        Ok(())
    } else {
        Err(bad("endpoint is not a known browser push service"))
    }
}

// ---- state access ---------------------------------------------------------------------------------------

/// Local `(date, minutes since midnight)` of `now_ms` in the server time zone.
pub fn local_now<D: ServerApp>(app: &AppState<D>, now_ms: i64) -> LocalNow {
    let tz = app.0.timezone();
    match jiff::Timestamp::from_millisecond(now_ms) {
        Ok(ts) => {
            let z = ts.to_zoned_datetime(tz.clone());
            LocalNow {
                now_ms,
                date: z.date().to_string(),
                minutes: i32::from(z.hour()) * 60 + i32::from(z.minute()),
            }
        }
        Err(_) => LocalNow {
            now_ms,
            date: String::new(),
            minutes: 0,
        },
    }
}

/// Notifications that are due now for the given preferences (what a poller would show).
pub fn due_now<D: ServerApp>(
    app: &AppState<D>,
    prefs: &serde_json::Value,
) -> (LocalNow, Vec<Notification>) {
    let now = local_now(app, app.now());
    let items = app.with_log(|log| D::due_notifications(log, prefs, &now));
    (now, items)
}

// ---- scheduler -------------------------------------------------------------------------------------------

/// Send one notification to one device and book the outcome.
async fn send_one<D: ServerApp>(
    app: &AppState<D>,
    sub: &PushSubscription,
    claim: Option<&str>,
    msg: &Notification,
) -> Delivery {
    let a = app.clone();
    let (s, m) = (sub.clone(), msg.clone());
    let now_s = app.now() / 1000;
    let vapid = app.0.vapid.clone();
    let contact = app.0.config.push_contact.clone();
    let d = tokio::task::spawn_blocking(move || {
        vapid
            .as_ref()
            .map_or(Delivery::Failed(0), |v| deliver(v, &contact, &s, &m, now_s))
    })
    .await
    .unwrap_or(Delivery::Failed(0));
    let (id, now) = (sub.id, a.now());
    let key = claim.map(str::to_owned);
    let _ = a
        .blocking(move |i| {
            match d {
                Delivery::Accepted => {
                    i.store().push_mark(id, true, now)?;
                }
                Delivery::Gone => {
                    i.store().push_delete_id(id)?;
                }
                Delivery::Failed(_) => {
                    if let Some(k) = &key {
                        i.store().push_unclaim(id, k)?;
                    }
                    if i.store().push_mark(id, false, now)? >= MAX_FAILURES {
                        i.store().push_delete_id(id)?;
                    }
                }
            }
            Ok(())
        })
        .await;
    d
}

/// One scheduler pass at `now_ms`; returns how many messages the push services accepted.
pub async fn tick<D: ServerApp>(app: &AppState<D>, now_ms: i64) -> ApiResult<usize> {
    let subs = app.blocking(|i| Ok(i.store().push_list()?)).await?;
    if subs.is_empty() || app.0.vapid.is_none() {
        return Ok(0);
    }
    let now = local_now(app, now_ms);
    let mut accepted = 0;
    for sub in subs {
        let Ok(prefs) = serde_json::from_str::<serde_json::Value>(&sub.prefs) else {
            continue;
        };
        let due = app.with_log(|log| D::due_notifications(log, &prefs, &now));
        for msg in due {
            let (sid, k) = (sub.id, msg.id.clone());
            let claimed = app
                .blocking(move |i| Ok(i.store().push_claim(sid, &k, now_ms)?))
                .await?;
            if claimed && send_one(app, &sub, Some(&msg.id), &msg).await == Delivery::Accepted {
                accepted += 1;
            }
        }
    }
    Ok(accepted)
}

/// The background task: a pass every `push_tick_seconds`, delivery marks of old days purged once a day.
pub fn spawn_scheduler<D: ServerApp>(app: AppState<D>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut shutdown = app.shutdown_signal();
        let every = Duration::from_secs(app.0.config.push_tick_seconds.max(1));
        let mut n = 0_u64;
        loop {
            tokio::select! {
                () = tokio::time::sleep(every) => {}
                _ = shutdown.wait_for(|s| *s) => return,
            }
            n += 1;
            let now = app.now();
            if let Err(e) = tick(&app, now).await {
                tracing::warn!(error = %e, "push scheduler pass failed");
            }
            if n.is_multiple_of(1440) {
                let _ = app
                    .blocking(move |i| Ok(i.store().push_purge_sent(now - 3 * 24 * 3600 * 1000)?))
                    .await;
            }
        }
    })
}

/// Send the test notification to one device now (`POST /api/v1/push/test`).
pub async fn send_test<D: ServerApp>(app: &AppState<D>, sub: &PushSubscription) -> Delivery {
    let msg = Notification {
        id: "test".into(),
        kind: "test".into(),
        title: D::TITLE.into(),
        body: "Test notification: Web Push works on this device.".into(),
        url: "/".into(),
    };
    send_one(app, sub, None, &msg).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vapid_authorization_is_a_three_part_jwt() {
        let v = Vapid::from_secret(&[7_u8; 32]).unwrap();
        let h = v.authorization("https://push.example", "mailto:a@b.c", 1_800_000_000);
        let t = h.strip_prefix("vapid t=").unwrap();
        let (jwt, k) = t.split_once(", k=").unwrap();
        assert_eq!(jwt.split('.').count(), 3);
        assert_eq!(k, v.public_key());
        assert!(v.public_key().len() >= 86);
    }

    #[test]
    fn endpoints_are_restricted_to_browser_push_services() {
        assert!(check_endpoint("https://fcm.googleapis.com/fcm/send/abc", false).is_ok());
        assert!(
            check_endpoint(
                "https://updates.push.services.mozilla.com/wpush/v2/abc",
                false
            )
            .is_ok()
        );
        assert!(check_endpoint("https://web.push.apple.com/abc", false).is_ok());
        assert!(check_endpoint("http://fcm.googleapis.com/x", false).is_err());
        assert!(check_endpoint("https://evil.example/x", false).is_err());
        assert!(check_endpoint("https://fcm.googleapis.com.evil.example/x", false).is_err());
        assert!(check_endpoint("http://127.0.0.1:9/x", true).is_ok());
        assert!(
            check_endpoint(
                &format!("https://fcm.googleapis.com/{}", "a".repeat(2000)),
                false
            )
            .is_err()
        );
    }
}

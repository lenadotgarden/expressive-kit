//! Shared harness: an in-process router over a temp database with a fixed clock.
#![allow(dead_code, missing_docs, clippy::pedantic)]

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use counter_server::CounterApp;
use http_body_util::BodyExt;
use kit_hlc::Id;
use kit_registry::Scope;
use kit_server::app::{AppState, Clock, IdGen};
use kit_server::build_router;
use kit_server::config::Config;
use kit_store::tokens::{generate_token, hash_token};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, Ordering};
use tower::ServiceExt;

/// 2026-12-19T12:00:00Z
pub const NOW: i64 = 1_797_681_600_000;

pub struct TmpDir(pub PathBuf);
impl TmpDir {
    pub fn new(tag: &str) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "kit-it-{}-{}-{}",
            tag,
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&p).unwrap();
        TmpDir(p)
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TmpDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct Resp {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}
impl Resp {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("not JSON ({e}): {}", String::from_utf8_lossy(&self.body)))
    }
    pub fn header(&self, k: &str) -> &str {
        self.headers
            .get(k)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

pub struct Harness {
    pub dir: TmpDir,
    pub app: AppState<CounterApp>,
    pub router: Router,
    pub clock: Arc<AtomicI64>,
    pub admin: String,
    pub write: String,
    pub read: String,
}

pub fn clock_of(a: &Arc<AtomicI64>) -> Clock {
    let a = a.clone();
    Arc::new(move || a.load(Ordering::SeqCst))
}

impl Harness {
    pub fn new() -> Self {
        Self::with(|_| {})
    }

    pub fn with(tweak: impl FnOnce(&mut Config)) -> Self {
        let dir = TmpDir::new("api");
        Self::in_dir(dir, tweak)
    }

    pub fn in_dir(dir: TmpDir, tweak: impl FnOnce(&mut Config)) -> Self {
        Self::built(dir, tweak, |b| b)
    }

    /// [`Harness::in_dir`] with a say in the server builder.
    pub fn built(
        dir: TmpDir,
        tweak: impl FnOnce(&mut Config),
        build: impl FnOnce(
            kit_server::ServerBuilder<CounterApp>,
        ) -> kit_server::ServerBuilder<CounterApp>,
    ) -> Self {
        let mut cfg = Config {
            data_dir: dir.path().join("data"),
            no_backup: true,
            ..Config::default()
        };
        tweak(&mut cfg);
        let clock = Arc::new(AtomicI64::new(NOW));
        let counter = Arc::new(AtomicU64::new(1));
        let ids: IdGen = Arc::new(move || {
            let n = counter.fetch_add(1, Ordering::SeqCst);
            Id::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0000 | (u128::from(n) << 32))
        });
        let app = build(counter_server::builder().tier_budgets(kit_server::TierBudgets::default()))
            .open(cfg, clock_of(&clock), ids)
            .expect("open app");
        let mk = |name: &str, scope: Scope| {
            let s = generate_token("cnt_");
            app.store()
                .create_token(name, scope, &hash_token(&s), NOW)
                .unwrap();
            s
        };
        let admin = mk("admin", Scope::Admin);
        let write = mk("write", Scope::Write);
        let read = mk("read", Scope::Read);
        let router = build_router::<CounterApp>(app.clone());
        Harness {
            dir,
            app,
            router,
            clock,
            admin,
            write,
            read,
        }
    }

    pub async fn send(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
        extra: &[(&str, &str)],
    ) -> Resp {
        let mut b = Request::builder().method(method).uri(path);
        if let Some(t) = token {
            b = b.header("authorization", format!("Bearer {t}"));
        }
        for (k, v) in extra {
            b = b.header(*k, *v);
        }
        let req = match body {
            Some(v) => b
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&v).unwrap()))
                .unwrap(),
            None => b.body(Body::empty()).unwrap(),
        };
        let res = self.router.clone().oneshot(req).await.unwrap();
        let (parts, body) = res.into_parts();
        let bytes = body.collect().await.unwrap().to_bytes().to_vec();
        Resp {
            status: parts.status,
            headers: parts.headers,
            body: bytes,
        }
    }

    pub async fn get(&self, path: &str, token: &str) -> Resp {
        self.send(Method::GET, path, Some(token), None, &[]).await
    }

    pub async fn post(&self, path: &str, token: &str, body: Value) -> Resp {
        self.send(Method::POST, path, Some(token), Some(body), &[])
            .await
    }

    /// `POST /api/v1/commands/{name}`, panics unless 200, returns the whole envelope.
    pub async fn cmd(&self, name: &str, input: Value) -> Value {
        let r = self
            .post(&format!("/api/v1/commands/{name}"), &self.write, input)
            .await;
        assert_eq!(r.status, 200, "{name}: {}", r.text());
        r.json()
    }

    /// Output of a command.
    pub async fn out(&self, name: &str, input: Value) -> Value {
        self.cmd(name, input).await["output"].clone()
    }

    /// One MCP JSON-RPC request over streamable HTTP; returns the parsed response object.
    pub async fn rpc(&self, token: &str, method: &str, params: Value) -> Value {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let r = self
            .send(
                Method::POST,
                "/mcp",
                Some(token),
                Some(body),
                &[
                    ("accept", "application/json, text/event-stream"),
                    ("host", "localhost:3160"),
                    ("mcp-protocol-version", "2025-11-25"),
                ],
            )
            .await;
        assert!(
            r.status.is_success(),
            "mcp {method}: {} {}",
            r.status,
            r.text()
        );
        let text = r.text();
        // json_response mode returns a JSON body; tolerate an SSE `data:` frame too
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            return v;
        }
        let data = text
            .lines()
            .filter_map(|l| l.strip_prefix("data:"))
            .map(str::trim)
            .find(|d| d.starts_with('{'))
            .unwrap_or_else(|| panic!("unparsable MCP response: {text}"));
        serde_json::from_str(data).unwrap()
    }
}

/// Replace every UUID in `v` by `<uuidN>` (N = order of first appearance) so results of two
/// independent databases can be compared.
pub fn mask_uuids(v: &Value) -> Value {
    fn mask_str(s: &str, seen: &mut Vec<String>) -> String {
        let b = s.as_bytes();
        let mut out = String::new();
        let mut i = 0;
        while i < b.len() {
            if i + 36 <= b.len() && looks_uuid(&s[i..i + 36]) {
                let id = s[i..i + 36].to_owned();
                let n = seen.iter().position(|x| *x == id).unwrap_or_else(|| {
                    seen.push(id);
                    seen.len() - 1
                });
                out.push_str(&format!("<uuid{n}>"));
                i += 36;
            } else {
                let ch = s[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
            }
        }
        out
    }
    fn looks_uuid(s: &str) -> bool {
        s.bytes().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == b'-',
            _ => c.is_ascii_hexdigit(),
        })
    }
    fn walk(v: &Value, seen: &mut Vec<String>) -> Value {
        match v {
            Value::String(s) => Value::String(mask_str(s, seen)),
            Value::Array(a) => Value::Array(a.iter().map(|x| walk(x, seen)).collect()),
            Value::Object(m) => {
                Value::Object(m.iter().map(|(k, x)| (k.clone(), walk(x, seen))).collect())
            }
            other => other.clone(),
        }
    }
    walk(v, &mut Vec::new())
}

/// A wire op of the counter domain.
pub fn wire_op(n: u32, dev: &str, t: u64, kind: &str, payload: Value) -> Value {
    json!({
        "id": format!("0190dddd-0000-7000-8000-{n:012}"), "device": dev,
        "hlc": format!("{t:015}-00000-{dev}"),
        "recorded_at": t, "occurred_at": t, "tz_offset_min": 60, "local_date": "2026-12-19",
        "kind": kind, "payload": payload, "v": 1
    })
}

/// Change the payload of the first sealed op directly in the SQLite file (simulates tampering).
pub fn tamper_sealed_payload(db: &Path) {
    let c = rusqlite::Connection::open(db).unwrap();
    c.execute("UPDATE ops SET payload = replace(payload, '\"grand_total\":0', '\"grand_total\":999') WHERE seal_seq = 1", []).unwrap();
}

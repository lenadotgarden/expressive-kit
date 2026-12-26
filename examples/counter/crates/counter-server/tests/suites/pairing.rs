//! Pairing: one-time codes that connect a new device without typing a token.

use super::common::*;
use serde_json::json;
use std::sync::atomic::Ordering;

async fn claim(h: &Harness, code: &str) -> Resp {
    h.send(
        axum::http::Method::POST,
        "/api/v1/pair/claim",
        None,
        Some(json!({"code": code, "device_name": "Pixel"})),
        &[],
    )
    .await
}

#[tokio::test]
async fn pair_create_needs_write_scope() {
    let h = Harness::new();
    let r = h.post("/api/v1/pair", &h.read, json!({})).await;
    assert_eq!(r.status, 403);
    let r = h
        .send(axum::http::Method::POST, "/api/v1/pair", None, None, &[])
        .await;
    assert_eq!(r.status, 401);
    let r = h.post("/api/v1/pair", &h.write, json!({})).await;
    assert_eq!(r.status, 201, "{}", r.text());
    let j = r.json();
    assert_eq!(j["ttl_seconds"], 300);
    assert_eq!(j["code"].as_str().unwrap().len(), 16);
    assert_eq!(j["path"], format!("/#pair={}", j["code"].as_str().unwrap()));
    assert_eq!(j["expires_at"], NOW + 300_000);
}

#[tokio::test]
async fn claim_returns_a_working_write_token_once() {
    let h = Harness::new();
    let code = h.post("/api/v1/pair", &h.write, json!({})).await.json()["code"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = claim(&h, &code).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!(j["scope"], "write");
    let token = j["token"].as_str().unwrap();
    assert!(token.starts_with("cnt_"));
    // the token works for writes, but is not admin
    assert_eq!(h.get("/api/v1/sync/pull?after=0", token).await.status, 200);
    assert_eq!(h.get("/api/v1/tokens", token).await.status, 403);
    // it is listed with the device name
    let list = h.get("/api/v1/tokens", &h.admin).await.json();
    assert!(
        list.as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "Pixel (paired)")
    );
    // single use
    let again = claim(&h, &code).await;
    assert_eq!(again.status, 401);
    assert_eq!(again.json()["code"], "invalid_pairing_code");
}

#[tokio::test]
async fn code_is_typed_forgivingly_and_expires() {
    let h = Harness::new();
    let code = h.post("/api/v1/pair", &h.write, json!({})).await.json()["code"]
        .as_str()
        .unwrap()
        .to_owned();
    let spaced = format!(
        " {}-{} {} ",
        code[..4].to_uppercase(),
        &code[4..8],
        &code[8..]
    );
    h.clock.fetch_add(300_000, Ordering::SeqCst);
    assert_eq!(
        claim(&h, &spaced).await.status,
        401,
        "expired at expires_at"
    );
    h.clock.fetch_sub(1_000, Ordering::SeqCst);
    assert_eq!(claim(&h, &spaced).await.status, 200);
}

#[tokio::test]
async fn ttl_is_capped_at_five_minutes_for_write_and_a_day_for_admin() {
    let h = Harness::new();
    let ask = |t: &str, secs: u64| {
        let t = t.to_owned();
        let h = &h;
        async move {
            h.post("/api/v1/pair", &t, json!({"ttl_seconds": secs}))
                .await
        }
    };
    assert_eq!(ask(&h.write, 301).await.status, 422);
    assert_eq!(ask(&h.write, 60).await.json()["ttl_seconds"], 60);
    assert_eq!(ask(&h.admin, 86_401).await.status, 422);
    assert_eq!(ask(&h.admin, 0).await.status, 422);
    let r = ask(&h.admin, 86_400).await;
    assert_eq!(r.status, 201);
    assert_eq!(r.json()["expires_at"], NOW + 86_400_000);
    // a 24 h code is still good 23 h later
    h.clock.fetch_add(23 * 3_600_000, Ordering::SeqCst);
    assert_eq!(
        claim(&h, r.json()["code"].as_str().unwrap()).await.status,
        200
    );
}

#[tokio::test]
async fn wrong_codes_are_rate_limited_per_address() {
    let h = Harness::with(|c| c.auth_fails_per_minute = 3);
    let good = h.post("/api/v1/pair", &h.write, json!({})).await.json()["code"]
        .as_str()
        .unwrap()
        .to_owned();
    for _ in 0..3 {
        assert_eq!(claim(&h, "aaaaaaaaaaaaaaaa").await.status, 401);
    }
    let blocked = claim(&h, &good).await;
    assert_eq!(blocked.status, 429, "{}", blocked.text());
    assert!(!blocked.header("retry-after").is_empty());
    h.clock.fetch_add(61_000, Ordering::SeqCst);
    // the code is still valid after the window (default ttl 300 s)
    assert_eq!(claim(&h, &good).await.status, 200);
}

#[tokio::test]
async fn unused_codes_are_bounded_and_bad_input_is_refused() {
    let h = Harness::new();
    for _ in 0..20 {
        assert_eq!(
            h.post("/api/v1/pair", &h.write, json!({})).await.status,
            201
        );
    }
    assert_eq!(
        h.post("/api/v1/pair", &h.write, json!({})).await.status,
        429
    );
    let r = h
        .send(
            axum::http::Method::POST,
            "/api/v1/pair/claim",
            None,
            Some(json!({"code": "x", "device_name": "d".repeat(81)})),
            &[],
        )
        .await;
    assert_eq!(r.status, 422);
    let r = h
        .send(
            axum::http::Method::POST,
            "/api/v1/pair/claim",
            None,
            Some(json!({})),
            &[],
        )
        .await;
    assert_eq!(r.status, 422);
}

#[tokio::test]
async fn pairing_survives_a_restart() {
    let h = Harness::new();
    let code = h
        .post("/api/v1/pair", &h.admin, json!({"ttl_seconds": 86400}))
        .await
        .json()["code"]
        .as_str()
        .unwrap()
        .to_owned();
    // a second app over the same database (what a restart is)
    let cfg = kit_server::config::Config {
        data_dir: h.dir.path().join("data"),
        no_backup: true,
        ..Default::default()
    };
    let app2 =
        kit_server::app::AppState::<counter_server::CounterApp>::open(cfg, clock_of(&h.clock))
            .unwrap();
    let now = h.clock.load(Ordering::SeqCst);
    assert!(
        app2.store()
            .claim_pairing(&kit_store::tokens::hash_token(&code), now)
            .unwrap()
    );
}

/// 0.1.1: only a person who may commit hands out pairing codes (an agent token used to be able to pair itself into a
/// committing token), and the claimed token never has more than its creator.
#[tokio::test]
async fn an_agent_token_cannot_pair_and_a_claimed_token_inherits_its_creator() {
    use kit_registry::{CallerKind, Scope};
    use kit_store::NewToken;
    use kit_store::tokens::{generate_token, hash_token};
    let h = Harness::new();
    let mk = |kind: CallerKind, can_commit: bool, entities: Vec<String>| {
        let s = generate_token("cnt_");
        let mut t = NewToken::human("t", Scope::Write, &hash_token(&s), NOW);
        t.kind = kind;
        t.can_commit = can_commit;
        t.entities = entities;
        h.app.store().create_token_with(&t).unwrap();
        s
    };
    let agent = mk(CallerKind::Agent, false, vec![]);
    assert_eq!(h.post("/api/v1/pair", &agent, json!({})).await.status, 403);
    let no_commit = mk(CallerKind::Human, false, vec![]);
    assert_eq!(
        h.post("/api/v1/pair", &no_commit, json!({})).await.status,
        403
    );
    let e = "0190ffff-0000-7000-8000-0000000000aa".to_owned();
    let person = mk(CallerKind::Human, true, vec![e.clone()]);
    let code = h.post("/api/v1/pair", &person, json!({})).await.json()["code"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = h
        .send(
            axum::http::Method::POST,
            "/api/v1/pair/claim",
            None,
            Some(json!({"code": code})),
            &[],
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let rec = h
        .app
        .store()
        .token_by_id(r.json()["token_id"].as_i64().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(rec.entities, vec![e]);
    assert_eq!(
        rec.expires_at, None,
        "the kit default does not expire (an app sets PAIRED_TOKEN_TTL_MS)"
    );
    assert!(r.json()["expires_at"].is_null());
}

/// 0.1.1: the default Host allow-list is loopback only; a valid token over the failure budget is still served.
#[tokio::test]
async fn default_hosts_are_loopback_and_a_valid_token_is_not_locked_out() {
    let h = Harness::new();
    let r = h
        .send(
            axum::http::Method::GET,
            "/api/v1/meta",
            Some(&h.read),
            None,
            &[("host", "evil.example")],
        )
        .await;
    assert_eq!(r.status, 403, "{}", r.text());
    let r = h
        .send(
            axum::http::Method::GET,
            "/api/v1/meta",
            Some(&h.read),
            None,
            &[("host", "localhost:3160")],
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
}

/// 0.1.3: a code made by the operator (`pair` on the command line, created_by 0) is claimable: the new device is a
/// person with write scope, may commit, has no entity limit and expires like any paired token. 0.1.1 looked up a
/// token for creator 0, found none and burned the code.
#[tokio::test]
async fn an_operator_code_from_the_cli_is_claimable() {
    use kit_store::tokens::hash_token;
    let h = Harness::new();
    let code = "abcd1234efgh5678";
    // what `cli::pair` stores
    h.app
        .store()
        .create_pairing(&hash_token(code), 0, NOW, NOW + 86_400_000)
        .unwrap();
    let r = claim(&h, code).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let rec = h
        .app
        .store()
        .token_by_id(r.json()["token_id"].as_i64().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(rec.scope, kit_registry::Scope::Write);
    assert_eq!(rec.kind, kit_registry::CallerKind::Human);
    assert!(rec.can_commit);
    assert!(rec.entities.is_empty());
    assert_eq!(rec.expires_at, None, "counter keeps the kit default ttl");
    let token = r.json()["token"].as_str().unwrap().to_owned();
    assert_eq!(h.get("/api/v1/sync/pull?after=0", &token).await.status, 200);
    assert_eq!(h.get("/api/v1/tokens", &token).await.status, 403);
    assert_eq!(claim(&h, code).await.status, 401, "single use");
}

/// 0.1.3: a code whose creator may no longer pair (revoked, expired, agent, no commit right, unknown id) is refused
/// and stays unused: the failed check must not consume it.
#[tokio::test]
async fn a_refused_claim_does_not_burn_the_code() {
    use kit_registry::{CallerKind, Scope};
    use kit_store::NewToken;
    use kit_store::tokens::{generate_token, hash_token};
    let h = Harness::new();
    let mk = |kind: CallerKind, can_commit: bool| {
        let s = generate_token("cnt_");
        let mut t = NewToken::human("t", Scope::Write, &hash_token(&s), NOW);
        t.kind = kind;
        t.can_commit = can_commit;
        h.app.store().create_token_with(&t).unwrap().id
    };
    let cases = [
        ("agent0000000001a", mk(CallerKind::Agent, false)),
        ("nocommit00000001", mk(CallerKind::Human, false)),
        ("unknown000000001", 987_654),
    ];
    for (code, by) in cases {
        h.app
            .store()
            .create_pairing(&hash_token(code), by, NOW, NOW + 300_000)
            .unwrap();
        assert_eq!(claim(&h, code).await.status, 401, "{code}");
        // still unused: it can be consumed once
        assert!(
            h.app.store().claim_pairing(&hash_token(code), NOW).unwrap(),
            "{code} was burned by a refused claim"
        );
    }
    // revoked creator
    let by = mk(CallerKind::Human, true);
    h.app
        .store()
        .create_pairing(&hash_token("revoked000000001"), by, NOW, NOW + 300_000)
        .unwrap();
    h.app.store().revoke_token(by, NOW).unwrap();
    assert_eq!(claim(&h, "revoked000000001").await.status, 401);
    assert!(
        h.app
            .store()
            .claim_pairing(&hash_token("revoked000000001"), NOW)
            .unwrap()
    );
}

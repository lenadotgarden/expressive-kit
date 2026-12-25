//! The registry through REST, MCP and OpenAPI: one table, three transports, identical behaviour.

use super::common::*;
use axum::http::Method;
use serde_json::{Value, json};

fn tool_text(r: &Value) -> Value {
    serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap_or("null"))
        .unwrap_or(Value::Null)
}

#[tokio::test]
async fn aliases_and_commands_do_the_same_thing() {
    let h = Harness::new();
    let r = h
        .post("/api/v1/counters", &h.write, json!({"name": "Water"}))
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let id = r.json()["output"]["id"].as_str().unwrap().to_owned();
    let r = h
        .post(
            &format!("/api/v1/counters/{id}/incr"),
            &h.write,
            json!({"by": 3}),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let list = h.get("/api/v1/counters", &h.read).await.json();
    assert_eq!(list["output"]["counters"][0]["total"], 3);
    let one = h
        .get(&format!("/api/v1/counters/{id}"), &h.read)
        .await
        .json();
    assert_eq!(one["output"], list["output"]["counters"][0]);
    assert_eq!(
        h.out("counter_get", json!({"counter_id": id})).await,
        one["output"]
    );
    let r = h
        .send(
            Method::PUT,
            &format!("/api/v1/counters/{id}"),
            Some(&h.write),
            Some(json!({"name": "H2O"})),
            &[],
        )
        .await;
    assert_eq!(r.json()["output"]["name"], "H2O");
}

#[tokio::test]
async fn scopes_are_enforced_and_errors_are_problem_json() {
    let h = Harness::new();
    let r = h
        .post(
            "/api/v1/commands/counter_create",
            &h.read,
            json!({"name": "x"}),
        )
        .await;
    assert_eq!(r.status, 403);
    assert_eq!(r.header("content-type"), "application/problem+json");
    let p = r.json();
    assert_eq!(p["code"], "forbidden");
    assert_eq!(p["type"], "urn:counter:problem:forbidden");
    assert_eq!(
        h.post("/api/v1/commands/nope", &h.write, json!({}))
            .await
            .status,
        404
    );
    let r = h
        .post(
            "/api/v1/commands/counter_create",
            &h.write,
            json!({"name": ""}),
        )
        .await;
    assert_eq!(
        (
            r.status.as_u16(),
            r.json()["code"].as_str().unwrap().to_owned()
        ),
        (422, "invalid_value".to_owned())
    );
    assert_eq!(h.get("/api/v1/counters", "cnt_nope").await.status, 401);
}

#[tokio::test]
async fn idempotency_key_replays_and_detects_reuse() {
    let h = Harness::new();
    let key = [("idempotency-key", "k-1")];
    let go = |body: Value| {
        h.send(
            Method::POST,
            "/api/v1/commands/counter_create",
            Some(&h.write),
            Some(body),
            &key,
        )
    };
    let a = go(json!({"name": "a"})).await;
    let b = go(json!({"name": "a"})).await;
    assert_eq!((a.status.as_u16(), b.status.as_u16()), (200, 200));
    assert_eq!(a.json(), b.json(), "the first result is replayed");
    assert_eq!(
        h.out("counter_list", json!({})).await["counters"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "applied once"
    );
    assert_eq!(go(json!({"name": "different"})).await.status, 409);
}

#[tokio::test]
async fn confirmation_and_required_keys_guard_sensitive_commands() {
    let h = Harness::new();
    let id = h.out("counter_create", json!({"name": "a"})).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let url = "/api/v1/commands/counter_delete";
    let body = json!({"counter_id": id});
    let key = ("idempotency-key", "del-1");
    // no key, no confirm: the key requirement is reported first, both are 4xx and change nothing
    let r = h
        .send(Method::POST, url, Some(&h.write), Some(body.clone()), &[])
        .await;
    assert_eq!(
        (
            r.status.as_u16(),
            r.json()["code"].as_str().unwrap().to_owned()
        ),
        (428, "confirmation_required".to_owned())
    );
    let r = h
        .send(
            Method::POST,
            url,
            Some(&h.write),
            Some(body.clone()),
            &[("x-confirm", "true")],
        )
        .await;
    assert_eq!(
        (
            r.status.as_u16(),
            r.json()["code"].as_str().unwrap().to_owned()
        ),
        (400, "idempotency_key_required".to_owned())
    );
    assert_eq!(
        h.out("counter_list", json!({})).await["counters"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let r = h
        .send(
            Method::POST,
            url,
            Some(&h.write),
            Some(body.clone()),
            &[("x-confirm", "true"), key],
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(
        h.out("counter_list", json!({})).await["counters"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    // the alias carries the flags too
    let r = h
        .send(
            Method::DELETE,
            &format!("/api/v1/counters/{id}"),
            Some(&h.write),
            None,
            &[],
        )
        .await;
    assert_eq!(r.status, 428);
}

#[tokio::test]
async fn sealed_period_close_is_admin_only_chained_and_verifiable() {
    let h = Harness::new();
    h.out("counter_create", json!({"name": "a"})).await;
    let url = "/api/v1/commands/period_close";
    let hdr = [("idempotency-key", "p-1")];
    let r = h
        .send(
            Method::POST,
            url,
            Some(&h.write),
            Some(json!({"label": "2026-12"})),
            &hdr,
        )
        .await;
    assert_eq!(r.status, 403, "write scope is not enough");
    let r = h
        .send(
            Method::POST,
            url,
            Some(&h.admin),
            Some(json!({"label": "2026-12"})),
            &hdr,
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["output"]["seq"], 1);
    let r2 = h
        .send(
            Method::POST,
            url,
            Some(&h.admin),
            Some(json!({"label": "2027-01"})),
            &[("idempotency-key", "p-2")],
        )
        .await;
    assert_eq!(r2.json()["output"]["seq"], 2);
    let periods = h.get("/api/v1/periods", &h.read).await.json()["output"]["periods"].clone();
    assert_eq!(periods.as_array().unwrap().len(), 2);
    assert_eq!(
        periods[1]["prev_hash"], periods[0]["hash"],
        "the chain links"
    );
    // pulled ops carry the seal; the endpoint and the command verify the chain
    let pulled = h.get("/api/v1/sync/pull?after=0", &h.read).await.json();
    let sealed: Vec<&Value> = pulled["ops"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["op"]["seal"].is_object())
        .collect();
    assert_eq!(sealed.len(), 2);
    let chain = h.get("/api/v1/chain", &h.read).await.json();
    assert_eq!(
        (chain["ok"].clone(), chain["len"].clone()),
        (json!(true), json!(2))
    );
    assert_eq!(h.out("ledger_verify", json!({})).await["ok"], true);
    // tampering with the database is detected by the endpoint and refused at startup
    let db = h.dir.path().join("data/counter.db");
    tamper_sealed_payload(&db);
    let chain = h.get("/api/v1/chain", &h.read).await.json();
    assert_eq!(chain["ok"], false, "{chain}");
    let cfg = kit_server::config::Config {
        data_dir: h.dir.path().join("data"),
        no_backup: true,
        ..Default::default()
    };
    let e = kit_server::app::AppState::<counter_server::CounterApp>::open(cfg, clock_of(&h.clock))
        .err()
        .expect("must refuse to start");
    assert!(e.to_string().contains("sealed op chain"), "{e}");
}

#[tokio::test]
async fn mcp_lists_tools_runs_them_and_honours_scope_and_confirmation() {
    let h = Harness::new();
    let tools = h.rpc(&h.write, "tools/list", json!({})).await;
    let list = tools["result"]["tools"].as_array().unwrap();
    assert_eq!(
        list.len(),
        9,
        "the tools the write scope may call (admin commands are hidden)"
    );
    let all = h.rpc(&h.admin, "tools/list", json!({})).await;
    assert_eq!(
        all["result"]["tools"].as_array().unwrap().len(),
        12,
        "one tool per command"
    );
    let del = list.iter().find(|t| t["name"] == "counter_delete").unwrap();
    assert!(del["inputSchema"]["properties"]["confirm"].is_object());
    assert_eq!(del["annotations"]["destructiveHint"], true);
    let created = h
        .rpc(
            &h.write,
            "tools/call",
            json!({"name": "counter_create", "arguments": {"name": "m"}}),
        )
        .await;
    assert_eq!(created["result"]["isError"], false, "{created}");
    let id = tool_text(&created)["id"].as_str().unwrap().to_owned();
    // REST sees what MCP wrote
    assert_eq!(
        h.out("counter_get", json!({"counter_id": id})).await["name"],
        "m"
    );
    // read token cannot write
    let r = h
        .rpc(
            &h.read,
            "tools/call",
            json!({"name": "counter_create", "arguments": {"name": "no"}}),
        )
        .await;
    assert_eq!(r["result"]["isError"], true);
    assert_eq!(tool_text(&r)["code"], "forbidden");
    // delete needs confirm: true, and (key required) is REST only
    let r = h
        .rpc(
            &h.write,
            "tools/call",
            json!({"name": "counter_delete", "arguments": {"counter_id": id}}),
        )
        .await;
    assert_eq!(tool_text(&r)["code"], "confirmation_required");
    let r = h
        .rpc(
            &h.write,
            "tools/call",
            json!({"name": "counter_delete", "arguments": {"counter_id": id, "confirm": true}}),
        )
        .await;
    assert_eq!(tool_text(&r)["code"], "idempotency_key_required");
    // resources and prompts come from the app
    let res = h.rpc(&h.read, "resources/list", json!({})).await;
    assert_eq!(res["result"]["resources"][0]["uri"], "counter://all");
    let read = h
        .rpc(&h.read, "resources/read", json!({"uri": "counter://all"}))
        .await;
    assert!(
        read["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("\"m\"")
    );
    let p = h
        .rpc(&h.read, "prompts/get", json!({"name": "daily_tally"}))
        .await;
    assert!(
        p["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("counter_incr")
    );
}

#[tokio::test]
async fn openapi_is_generated_from_the_table_and_matches_the_snapshot() {
    let h = Harness::new();
    let doc = h.get("/api/v1/openapi.json", &h.read).await;
    assert_eq!(doc.status, 200);
    let v = doc.json();
    assert_eq!(v["openapi"], "3.1.0");
    assert_eq!(v["info"]["title"], "Counter API");
    for p in [
        "/api/v1/commands/counter_create",
        "/api/v1/counters/{id}/incr",
        "/api/v1/sync/push",
        "/api/v1/chain",
        "/api/v1/push/due",
    ] {
        assert!(v["paths"][p].is_object(), "{p}");
    }
    let op = &v["paths"]["/api/v1/commands/counter_delete"]["post"];
    assert_eq!(op["x-kit-needs-confirmation"], true);
    assert_eq!(op["x-kit-idempotency"], "key_required");
    assert!(
        op["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "X-Confirm")
    );
    // snapshot: regenerate with UPDATE_OPENAPI=1
    let pretty = kit_server::openapi::pretty::<counter_server::CounterApp>(&h.app.0.catalog);
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../openapi.json");
    if std::env::var_os("UPDATE_OPENAPI").is_some() {
        std::fs::write(&path, &pretty).unwrap();
    }
    let on_disk = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(
        on_disk, pretty,
        "examples/counter/openapi.json is stale: UPDATE_OPENAPI=1 cargo test -p counter-server"
    );
}

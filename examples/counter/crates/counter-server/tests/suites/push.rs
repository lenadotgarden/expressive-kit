//! Web Push: subscription, scheduler pass, once-only delivery, preferences, poller endpoint. A fake push
//! service (a TCP listener answering 201) stands in for the browsers' push services.

use super::common::*;
use axum::http::Method;
use base64ct::{Base64UrlUnpadded, Encoding};
use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Accepts connections, reads one request, answers `status`. Returns (port, request counter).
fn fake_push_service(status: u16) -> (u16, Arc<AtomicUsize>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let n = Arc::new(AtomicUsize::new(0));
    let n2 = n.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { break };
            let mut buf = vec![0_u8; 65_536];
            let mut got = 0;
            // read headers, then the declared body
            loop {
                let k = s.read(&mut buf[got..]).unwrap_or(0);
                if k == 0 {
                    break;
                }
                got += k;
                let text = String::from_utf8_lossy(&buf[..got]).into_owned();
                if let Some(end) = text.find("\r\n\r\n") {
                    let len = text
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if got >= end + 4 + len {
                        break;
                    }
                }
            }
            n2.fetch_add(1, Ordering::SeqCst);
            let _ = write!(
                s,
                "HTTP/1.1 {status} X\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            );
        }
    });
    (port, n)
}

fn keys() -> serde_json::Value {
    let sk = p256::ecdsa::SigningKey::from_slice(&[7_u8; 32]).unwrap();
    let public = sk.verifying_key().to_sec1_point(false);
    json!({"p256dh": Base64UrlUnpadded::encode_string(public.as_bytes()), "auth": Base64UrlUnpadded::encode_string(&[9_u8; 16])})
}

fn harness() -> Harness {
    Harness::with(|c| {
        c.push_allow_any_endpoint = true;
        c.no_push = false;
        c.timezone = "UTC".into();
    })
}

async fn subscribe(h: &Harness, port: u16, prefs: serde_json::Value) -> serde_json::Value {
    let r = h
        .send(
            Method::PUT,
            "/api/v1/push/subscription",
            Some(&h.write),
            Some(json!({"endpoint": format!("http://127.0.0.1:{port}/push/1"), "keys": keys(), "label": "test phone", "prefs": prefs})),
            &[],
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    r.json()
}

#[tokio::test]
async fn scheduler_sends_each_notification_once_per_device() {
    let h = harness();
    let (port, hits) = fake_push_service(201);
    let cfg = h.get("/api/v1/push/config", &h.read).await.json();
    assert_eq!(cfg["enabled"], true);
    assert!(cfg["public_key"].as_str().unwrap().len() > 80);
    let dev = subscribe(&h, port, json!({"remind_at_min": 600})).await;
    assert_eq!(dev["prefs"], json!({"remind_at_min": 600}));
    // 12:00 UTC, nothing counted today, after 10:00 -> one notification
    assert_eq!(kit_server::push::tick(&h.app, NOW).await.unwrap(), 1);
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    // the same pass again sends nothing: the (device, id) mark is set
    assert_eq!(
        kit_server::push::tick(&h.app, NOW + 60_000).await.unwrap(),
        0
    );
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    // tomorrow is a new notification id
    assert_eq!(
        kit_server::push::tick(&h.app, NOW + 24 * 3_600_000)
            .await
            .unwrap(),
        1
    );
    assert_eq!(hits.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn nothing_is_sent_when_the_app_has_nothing_to_say() {
    let h = harness();
    let (port, hits) = fake_push_service(201);
    subscribe(&h, port, json!({"remind_at_min": 600})).await;
    let c = h.out("counter_create", json!({"name": "a"})).await;
    h.out("counter_incr", json!({"counter_id": c["id"]})).await;
    assert_eq!(
        kit_server::push::tick(&h.app, NOW).await.unwrap(),
        0,
        "counted today"
    );
    // before the configured minute: nothing either
    let h2 = harness();
    let (p2, hits2) = fake_push_service(201);
    subscribe(&h2, p2, json!({"remind_at_min": 1000})).await;
    assert_eq!(kit_server::push::tick(&h2.app, NOW).await.unwrap(), 0);
    assert_eq!(
        (hits.load(Ordering::SeqCst), hits2.load(Ordering::SeqCst)),
        (0, 0)
    );
}

#[tokio::test]
async fn a_gone_subscription_is_forgotten_and_failures_release_the_claim() {
    let h = harness();
    let (gone, _) = fake_push_service(410);
    subscribe(&h, gone, json!({"remind_at_min": 0})).await;
    assert_eq!(kit_server::push::tick(&h.app, NOW).await.unwrap(), 0);
    assert!(
        h.app.store().push_list().unwrap().is_empty(),
        "410 removes the device"
    );
    let h = harness();
    let (bad, hits) = fake_push_service(500);
    subscribe(&h, bad, json!({"remind_at_min": 0})).await;
    assert_eq!(kit_server::push::tick(&h.app, NOW).await.unwrap(), 0);
    assert_eq!(kit_server::push::tick(&h.app, NOW + 1000).await.unwrap(), 0);
    assert_eq!(
        hits.load(Ordering::SeqCst),
        2,
        "a failed delivery is retried on the next pass"
    );
    assert_eq!(h.app.store().push_list().unwrap()[0].fail_count, 2);
}

#[tokio::test]
async fn prefs_are_validated_by_the_app_and_polling_needs_no_browser() {
    let h = harness();
    let (port, _) = fake_push_service(201);
    let r = h
        .send(Method::PUT, "/api/v1/push/subscription", Some(&h.write),
            Some(json!({"endpoint": format!("http://127.0.0.1:{port}/x"), "keys": keys(), "prefs": {"remind_at_min": 5000}})), &[])
        .await;
    assert_eq!(
        (
            r.status.as_u16(),
            r.json()["code"].as_str().unwrap().to_owned()
        ),
        (400, "invalid_value".to_owned())
    );
    let due = h
        .get(
            "/api/v1/push/due?prefs=%7B%22remind_at_min%22%3A0%7D",
            &h.read,
        )
        .await
        .json();
    assert_eq!(due["items"][0]["kind"], "daily");
    assert_eq!(due["date"], "2026-12-19");
    assert_eq!(
        h.get("/api/v1/push/due?prefs=not-json", &h.read)
            .await
            .status,
        400
    );
}

#[tokio::test]
async fn hostile_endpoints_are_refused_by_default() {
    let h = Harness::with(|c| c.no_push = false);
    for ep in [
        "http://127.0.0.1:9/x",
        "https://evil.example/x",
        "https://fcm.googleapis.com.evil.example/x",
    ] {
        let r = h
            .send(
                Method::PUT,
                "/api/v1/push/subscription",
                Some(&h.write),
                Some(json!({"endpoint": ep, "keys": keys()})),
                &[],
            )
            .await;
        assert_eq!(r.status, 400, "{ep}");
    }
}

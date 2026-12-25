//! Ten thousand people, all connected, on one control plane.
//!
//! Not run by default; it takes about a minute:
//!
//! ```sh
//! cargo test --release -p vpn10x-control --test scale -- --ignored --nocapture
//! ```
//!
//! It measures the control plane and its database. It does not push traffic
//! through WireGuard: that is a matter of gateway hardware and count.

mod common;

use axum::http::StatusCode;
use common::*;
use futures::{stream, StreamExt};
use serde_json::json;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::PgPool;
use std::time::{Duration, Instant};
use uuid::Uuid;
use vpn10x_control::services::reconciler;
use vpn10x_control::state::{hash_token, AppState};

const PEOPLE: i32 = 10_000;
const GATEWAYS: i32 = 5;
/// Requests in flight at once.
const CLIENTS: usize = 64;

fn report(what: &str, mut times: Vec<Duration>, wall: Duration) -> Duration {
    times.sort();
    let at = |q: f64| times[((times.len() - 1) as f64 * q) as usize];
    println!(
        "{what}: {} in {wall:.1?} ({:.0}/s), median {:.1?}, p99 {:.1?}, worst {:.1?}",
        times.len(),
        times.len() as f64 / wall.as_secs_f64(),
        at(0.5),
        at(0.99),
        at(1.0),
    );
    at(0.99)
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "takes about a minute; see the module docs"]
async fn ten_thousand_people(_: PgPoolOptions, options: PgConnectOptions) {
    // The shipped pool size, not the test default.
    let pool: PgPool = PgPoolOptions::new()
        .max_connections(20)
        .acquire_timeout(Duration::from_secs(30))
        .connect_with(options)
        .await
        .unwrap();
    let state = AppState::with_pool(test_config(), pool.clone());
    state.bootstrap().await.unwrap();
    let app = vpn10x_control::routes::router(state.clone());
    let (_, admin) = user_with_token(&pool, "admin@example.com", "admin").await;

    sqlx::raw_sql(&format!(
        r#"
        UPDATE networks SET cidr = '10.64.0.0/18';
        INSERT INTO groups (name) VALUES ('staff');
        INSERT INTO users (email) SELECT 'p' || i || '@example.com' FROM generate_series(1, {PEOPLE}) i;
        INSERT INTO group_memberships (group_id, user_id)
            SELECT g.id, u.id FROM groups g, users u WHERE u.role <> 'admin' AND g.name = 'staff';
        INSERT INTO devices (user_id, name, platform, wireguard_public_key)
            SELECT id, 'laptop', 'linux', 'key-' || email FROM users WHERE role <> 'admin';
        INSERT INTO access_tokens (user_id, token_hash, expires_at)
            SELECT id, encode(sha256(convert_to('t-' || email, 'UTF8')), 'hex'), NOW() + INTERVAL '1 hour'
            FROM users WHERE role <> 'admin';
        INSERT INTO gateways (name, public_key, endpoint, network_id, registration_token_hash,
                              auth_token_hash, last_heartbeat_at, capacity)
            SELECT 'gw' || i, 'gw' || i, 'gw:51820', n.id, 'x',
                   encode(sha256(convert_to('gw' || i, 'UTF8')), 'hex'), NOW() + INTERVAL '1 hour', 2500
            FROM generate_series(1, {GATEWAYS}) i, networks n;
        ANALYZE;
        "#
    ))
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        hash_token("gw1"),
        sqlx::query_scalar::<_, String>("SELECT auth_token_hash FROM gateways WHERE name = 'gw1'")
            .fetch_one(&pool)
            .await
            .unwrap()
    );
    let yaml = "apiVersion: vpn10x.com/v1\nkind: AccessPolicy\nmetadata:\n  name: staff\nspec:\n  \
                subjects:\n    groups: [staff]\n  resources: [development]\n  device:\n    \
                compliant: false\n  action:\n    connect: true\n";
    let (status, _) = post("/api/v1/policies/apply", json!({ "yaml": yaml }))
        .with_token(&admin)
        .send(&app)
        .await;
    assert_eq!(status, StatusCode::OK);
    let network: Uuid = sqlx::query_scalar("SELECT id FROM networks")
        .fetch_one(&pool)
        .await
        .unwrap();
    let devices: Vec<(String, Uuid)> = sqlx::query_as(
        "SELECT 't-' || u.email, d.id FROM devices d JOIN users u ON u.id = d.user_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    // Monday, nine o'clock.
    let started = Instant::now();
    let times: Vec<Duration> = stream::iter(devices)
        .map(|(token, device)| {
            let app = app.clone();
            tokio::spawn(async move {
                let t = Instant::now();
                let (status, body) = post(
                    "/api/v1/sessions",
                    json!({ "device_id": device, "network_id": network, "posture": [] }),
                )
                .with_token(&token)
                .send(&app)
                .await;
                assert_eq!(status, StatusCode::OK, "{body}");
                t.elapsed()
            })
        })
        .buffer_unordered(CLIENTS)
        .map(|r| r.unwrap())
        .collect()
        .await;
    let wall = started.elapsed();
    let connect_p99 = report("connect", times, wall);

    let (sessions, addresses, busiest, quietest): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM sessions WHERE status = 'active'), \
         (SELECT COUNT(DISTINCT address) FROM ipam_allocations), MAX(n), MIN(n) \
         FROM (SELECT COUNT(*) AS n FROM wireguard_peers GROUP BY gateway_id) l",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    println!("gateways carry between {quietest} and {busiest} tunnels");
    assert_eq!((sessions, addresses), (PEOPLE as i64, PEOPLE as i64));
    assert!(busiest <= 2500 + CLIENTS as i64);

    let gateways: Vec<(Uuid, String, i64)> =
        sqlx::query_as("SELECT id, name, config_version FROM gateways")
            .fetch_all(&pool)
            .await
            .unwrap();
    for (what, version) in [("full configuration", -1), ("unchanged heartbeat", 0)] {
        let mut times = vec![];
        let started = Instant::now();
        for (id, name, current) in gateways.iter().cycle().take(20) {
            use tower::ServiceExt;
            let version = if version < 0 { 0 } else { *current };
            let request = axum::http::Request::post(format!("/api/v1/gateways/{id}/heartbeat"))
                .header("authorization", format!("Bearer {name}"))
                .header("content-type", "application/json")
                .header(vpn10x_types::SKIP_UNCHANGED_HEADER, "1")
                .body(axum::body::Body::from(
                    json!({ "peer_count": 0, "config_version": version, "healthy": true })
                        .to_string(),
                ))
                .unwrap();
            let t = Instant::now();
            let response = app.clone().oneshot(request).await.unwrap();
            assert!(response.status().is_success());
            axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            times.push(t.elapsed());
        }
        report(what, times, started.elapsed());
    }

    let mut slowest = Duration::ZERO;
    for uri in [
        "/api/v1/admin/overview",
        "/api/v1/admin/people?limit=50",
        "/api/v1/admin/people?limit=50&offset=9950",
        "/api/v1/admin/people?search=p99&status=connected",
        "/api/v1/admin/people/p5000@example.com",
        "/api/v1/admin/events?limit=200",
    ] {
        let t = Instant::now();
        let (status, _) = get(uri).with_token(&admin).send(&app).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
        println!("GET {uri}: {:.1?}", t.elapsed());
        slowest = slowest.max(t.elapsed());
    }

    let emails: Vec<String> = (1..=500).map(|i| format!("p{i}@example.com")).collect();
    let t = Instant::now();
    let (_, body) = post(
        "/api/v1/admin/changes",
        json!({ "kind": "offboard", "emails": emails }),
    )
    .with_token(&admin)
    .send(&app)
    .await;
    assert!(body.as_array().unwrap().iter().all(|o| o["ok"] == true));
    println!("offboard 500 people: {:.1?}", t.elapsed());

    let t = Instant::now();
    reconciler::tick(&state).await.unwrap();
    let pass = t.elapsed();
    println!("reconciler pass over 9,500 tunnels: {pass:.1?}");

    sqlx::query(
        "UPDATE sessions SET expires_at = NOW() - INTERVAL '1 second' WHERE status = 'active'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let t = Instant::now();
    while sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM ipam_allocations")
        .fetch_one(&pool)
        .await
        .unwrap()
        > 0
    {
        reconciler::tick(&state).await.unwrap();
    }
    println!("expire 9,500 tunnels at once: {:.1?}", t.elapsed());

    // Generous: this guards against something quadratic, not a slow runner.
    assert!(connect_p99 < Duration::from_secs(2), "{connect_p99:?}");
    assert!(slowest < Duration::from_secs(1), "{slowest:?}");
    assert!(pass < Duration::from_secs(5), "{pass:?}");
}

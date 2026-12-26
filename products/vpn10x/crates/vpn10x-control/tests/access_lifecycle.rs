//! Granting access, taking it away, and what must be true of the tunnels
//! afterwards. Each of these was wrong, or impossible, before.

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;
use vpn10x_control::services::reconciler;
use vpn10x_control::state::AppState;

struct World {
    app: axum::Router,
    state: AppState,
    pool: PgPool,
    network: Uuid,
    admin: String,
}

/// A well-formed WireGuard key of this person's own.
fn key(email: &str) -> String {
    use base64::Engine;
    let mut bytes = [7u8; 32];
    for (slot, byte) in bytes.iter_mut().zip(email.bytes()) {
        *slot = byte;
    }
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

async fn world(pool: PgPool) -> World {
    world_with(pool, test_config()).await
}

async fn world_with(pool: PgPool, config: vpn10x_control::config::Config) -> World {
    let state = AppState::with_pool(config, pool.clone());
    state.bootstrap().await.unwrap();
    let app = vpn10x_control::routes::router(state.clone());
    let (_, admin) = user_with_token(&pool, "admin@example.com", "admin").await;
    let network = sqlx::query_scalar("SELECT id FROM networks WHERE name = 'development'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let world = World {
        app,
        state,
        pool,
        network,
        admin,
    };
    for group in ["staff", "extra"] {
        sqlx::query("INSERT INTO groups (name) VALUES ($1)")
            .bind(group)
            .execute(&world.pool)
            .await
            .unwrap();
    }
    world.policy("staff-access", "staff").await;
    world
}

impl World {
    async fn policy(&self, name: &str, group: &str) {
        let yaml = format!(
            "apiVersion: vpn10x.com/v1\nkind: AccessPolicy\nmetadata:\n  name: {name}\nspec:\n  \
             subjects:\n    groups: [{group}]\n  resources: [development]\n  \
             device:\n    compliant: false\n  action:\n    connect: true\n"
        );
        let (status, body) = post("/api/v1/policies/apply", json!({ "yaml": yaml }))
            .with_token(&self.admin)
            .send(&self.app)
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    async fn gateway(&self, name: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO gateways (name, public_key, endpoint, network_id, auth_token_hash, \
             registration_token_hash, last_heartbeat_at) \
             VALUES ($1, $1, 'gw:51820', $2, $1, $1, NOW()) RETURNING id",
        )
        .bind(name)
        .bind(self.network)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// Someone in `staff`, with a device.
    async fn staff(&self, email: &str) -> (Uuid, String, Uuid) {
        let (user, token) = user_with_token(&self.pool, email, "member").await;
        self.join(user, "staff").await;
        let device = self.device(user, &key(email)).await;
        (user, token, device)
    }

    async fn join(&self, user: Uuid, group: &str) {
        sqlx::query(
            "INSERT INTO group_memberships (group_id, user_id) SELECT id, $1 FROM groups WHERE name = $2",
        )
        .bind(user)
        .bind(group)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn device(&self, user: Uuid, key: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO devices (user_id, name, platform, wireguard_public_key) \
             VALUES ($1, 'laptop', 'linux', $2) RETURNING id",
        )
        .bind(user)
        .bind(key)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn connect(&self, token: &str, device: Uuid) -> (StatusCode, Value) {
        post(
            "/api/v1/sessions",
            json!({ "device_id": device, "network_id": self.network, "posture": [] }),
        )
        .with_token(token)
        .send(&self.app)
        .await
    }

    /// Connect, and insist that it worked: a test about ending tunnels proves
    /// nothing if there was never one.
    async fn up(&self, token: &str, device: Uuid) {
        let (status, body) = self.connect(token, device).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    async fn count(&self, sql: &str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }

    /// No live session, and nothing left behind by one.
    async fn assert_no_tunnels(&self) {
        for sql in [
            "SELECT COUNT(*) FROM sessions WHERE status = 'active'",
            "SELECT COUNT(*) FROM wireguard_peers",
            "SELECT COUNT(*) FROM ipam_allocations",
        ] {
            assert_eq!(self.count(sql).await, 0, "{sql}");
        }
    }

    async fn version(&self, gateway: Uuid) -> i64 {
        sqlx::query_scalar("SELECT config_version FROM gateways WHERE id = $1")
            .bind(gateway)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn change(&self, body: Value) -> (StatusCode, Value) {
        post("/api/v1/admin/changes", body)
            .with_token(&self.admin)
            .send(&self.app)
            .await
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn an_expired_session_gives_its_address_back_and_tells_the_gateway(pool: PgPool) {
    let w = world(pool).await;
    let gw = w.gateway("gw").await;
    let (_, token, device) = w.staff("a@example.com").await;
    assert_eq!(w.connect(&token, device).await.0, StatusCode::OK);
    let before = w.version(gw).await;
    sqlx::query("UPDATE sessions SET expires_at = NOW() - INTERVAL '1 second'")
        .execute(&w.pool)
        .await
        .unwrap();
    reconciler::tick(&w.state).await.unwrap();
    w.assert_no_tunnels().await;
    // Without this the gateway keeps the peer until something else changes.
    assert!(w.version(gw).await > before);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_small_network_survives_more_connects_than_it_has_addresses(pool: PgPool) {
    let w = world(pool).await;
    w.gateway("gw").await;
    sqlx::query("UPDATE networks SET cidr = '10.88.0.0/29'")
        .execute(&w.pool)
        .await
        .unwrap();
    let (_, token, device) = w.staff("a@example.com").await;
    for i in 0..20 {
        let (status, body) = w.connect(&token, device).await;
        assert_eq!(status, StatusCode::OK, "connect {i}: {body}");
    }
    // One device, one tunnel, one address — not twenty.
    assert_eq!(w.count("SELECT COUNT(*) FROM ipam_allocations").await, 1);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_full_network_says_so(pool: PgPool) {
    let w = world(pool).await;
    w.gateway("gw").await;
    sqlx::query("UPDATE networks SET cidr = '10.88.0.0/30'")
        .execute(&w.pool)
        .await
        .unwrap();
    let mut statuses = vec![];
    for i in 0..3 {
        let (_, token, device) = w.staff(&format!("u{i}@example.com")).await;
        statuses.push(w.connect(&token, device).await.0);
    }
    assert_eq!(statuses.last(), Some(&StatusCode::SERVICE_UNAVAILABLE));
    // A refused connect leaves nothing half-made.
    let sessions = w.count("SELECT COUNT(*) FROM sessions").await;
    assert_eq!(
        sessions,
        w.count("SELECT COUNT(*) FROM ipam_allocations").await
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_revoked_device_cannot_register_itself_back(pool: PgPool) {
    let w = world(pool).await;
    w.gateway("gw").await;
    let (_, token, device) = w.staff("a@example.com").await;
    w.up(&token, device).await;
    let (status, body) = w
        .change(json!({ "kind": "revoke_device", "device_id": device }))
        .await;
    assert_eq!((status, &body[0]["ok"]), (StatusCode::OK, &json!(true)));
    w.assert_no_tunnels().await;

    let register = |token: String| {
        post(
            "/api/v1/devices/register",
            json!({
                "name": "laptop", "platform": "linux",
                "wireguard_public_key": key("a@example.com"),
            }),
        )
        .with_token(&token)
    };
    assert_eq!(
        register(token.clone()).send(&w.app).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(w.connect(&token, device).await.0, StatusCode::FORBIDDEN);

    // An administrator can bring it back; the key is then its owner's alone.
    w.change(json!({ "kind": "restore_device", "device_id": device }))
        .await;
    assert_eq!(register(token.clone()).send(&w.app).await.0, StatusCode::OK);
    let (_, other) = user_with_token(&w.pool, "b@example.com", "member").await;
    assert_eq!(register(other).send(&w.app).await.0, StatusCode::FORBIDDEN);
}

#[sqlx::test(migrations = "../../migrations")]
async fn leaving_a_group_ends_the_tunnels_only_it_allowed(pool: PgPool) {
    let w = world(pool).await;
    w.gateway("gw").await;
    w.policy("extra-access", "extra").await;
    let (user, token, device) = w.staff("a@example.com").await;
    w.join(user, "extra").await;
    w.up(&token, device).await;

    let live = "SELECT COUNT(*) FROM sessions WHERE status = 'active'";
    // Still entitled through the other group: undisturbed.
    w.change(json!({ "kind": "change_groups", "emails": ["a@example.com"], "remove": ["extra"] }))
        .await;
    assert_eq!(w.count(live).await, 1);

    let group: Uuid = sqlx::query_scalar("SELECT id FROM groups WHERE name = 'staff'")
        .fetch_one(&w.pool)
        .await
        .unwrap();
    let (status, _) = delete(&format!("/api/v1/groups/{group}/members/{user}"))
        .with_token(&w.admin)
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK);
    w.assert_no_tunnels().await;
    assert_eq!(w.connect(&token, device).await.0, StatusCode::FORBIDDEN);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_narrower_policy_ends_tunnels_it_no_longer_allows(pool: PgPool) {
    let w = world(pool).await;
    w.gateway("gw").await;
    let (_, token, device) = w.staff("a@example.com").await;
    w.up(&token, device).await;
    w.policy("staff-access", "extra").await;
    w.assert_no_tunnels().await;
    // And the log says why.
    let explained = "SELECT COUNT(*) FROM audit_events WHERE action = 'session.revoke' \
                     AND details->>'reason' = 'no longer allowed by policy'";
    assert_eq!(w.count(explained).await, 1);
}

#[sqlx::test(migrations = "../../migrations")]
async fn offboarding_ends_everything_and_restoring_brings_back_no_credentials(pool: PgPool) {
    let w = world(pool).await;
    let gw = w.gateway("gw").await;
    let (user, token, device) = w.staff("a@example.com").await;
    w.up(&token, device).await;
    let before = w.version(gw).await;

    let (status, body) = w
        .change(json!({ "kind": "offboard", "emails": [" A@Example.com "] }))
        .await;
    assert_eq!(
        (status, &body[0]["ok"]),
        (StatusCode::OK, &json!(true)),
        "{body}"
    );
    w.assert_no_tunnels().await;
    assert!(w.version(gw).await > before);
    assert_eq!(w.connect(&token, device).await.0, StatusCode::UNAUTHORIZED);

    w.change(json!({ "kind": "restore", "emails": ["a@example.com"] }))
        .await;
    // The account is back; the token issued before is not.
    assert_eq!(w.connect(&token, device).await.0, StatusCode::UNAUTHORIZED);
    let audited = w
        .count(&format!(
            "SELECT COUNT(*) FROM audit_events WHERE user_id = '{user}' \
             AND action IN ('user.disable', 'user.enable') AND actor_id = 'admin@example.com'"
        ))
        .await;
    assert_eq!(audited, 2);
}

#[sqlx::test(migrations = "../../migrations")]
async fn disabling_through_the_older_api_is_as_thorough(pool: PgPool) {
    let w = world(pool).await;
    w.gateway("gw").await;
    let (user, token, device) = w.staff("a@example.com").await;
    w.up(&token, device).await;
    let (status, _) = put(&format!("/api/v1/users/{user}"), json!({ "active": false }))
        .with_token(&w.admin)
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK);
    w.assert_no_tunnels().await;
    assert_eq!(w.count("SELECT COUNT(*) FROM access_tokens t JOIN users u ON u.id = t.user_id WHERE u.email = 'a@example.com'").await, 0);

    // Deleting someone with history used to fail on the append-only audit log.
    let (status, body) = delete(&format!("/api/v1/users/{user}"))
        .with_token(&w.admin)
        .send(&w.app)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[sqlx::test(migrations = "../../migrations")]
async fn an_administrator_is_not_offboarded_by_accident(pool: PgPool) {
    let w = world(pool).await;
    user_with_token(&w.pool, "other-admin@example.com", "admin").await;
    let (_, body) = w
        .change(json!({
            "kind": "offboard",
            "emails": ["admin@example.com", "other-admin@example.com", "nobody@example.com"],
        }))
        .await;
    for outcome in body.as_array().unwrap() {
        assert_eq!(outcome["ok"], false, "{outcome}");
    }
    assert_eq!(
        w.count("SELECT COUNT(*) FROM users WHERE NOT active").await,
        0
    );
}

/// Revoking and connecting at the same moment must not leave a tunnel up for
/// someone who has been cut off, whichever wins.
#[sqlx::test(migrations = "../../migrations")]
async fn connecting_while_being_offboarded_never_leaves_a_tunnel(pool: PgPool) {
    let w = world(pool).await;
    w.gateway("gw").await;
    for i in 0..15 {
        let email = format!("racer{i}@example.com");
        let (_, token, device) = w.staff(&email).await;
        w.up(&token, device).await;
        let (_, (status, _)) = tokio::join!(
            w.connect(&token, device),
            w.change(json!({ "kind": "offboard", "emails": [email] })),
        );
        assert_eq!(status, StatusCode::OK);
        w.assert_no_tunnels().await;
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn connects_go_to_gateways_that_can_take_them(pool: PgPool) {
    let w = world(pool).await;
    let (a, b) = (w.gateway("a").await, w.gateway("b").await);
    for (name, sql) in [
        ("draining", "UPDATE gateways SET draining = TRUE WHERE name = 'draining'"),
        ("sick", "UPDATE gateways SET healthy = FALSE WHERE name = 'sick'"),
        ("gone", "UPDATE gateways SET last_heartbeat_at = NOW() - INTERVAL '10 minutes' WHERE name = 'gone'"),
    ] {
        w.gateway(name).await;
        sqlx::query(sql).execute(&w.pool).await.unwrap();
    }
    sqlx::query("UPDATE gateways SET capacity = 3 WHERE name IN ('a', 'b')")
        .execute(&w.pool)
        .await
        .unwrap();
    let mut last = StatusCode::OK;
    for i in 0..7 {
        let (_, token, device) = w.staff(&format!("u{i}@example.com")).await;
        last = w.connect(&token, device).await.0;
    }
    assert_eq!(last, StatusCode::SERVICE_UNAVAILABLE);
    for id in [a, b] {
        let peers: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM wireguard_peers WHERE gateway_id = $1")
                .bind(id)
                .fetch_one(&w.pool)
                .await
                .unwrap();
        assert_eq!(peers, 3);
    }
}

/// A device notices a dead gateway before the control plane does. Sending it
/// straight back there would only make it wait again.
#[sqlx::test(migrations = "../../migrations")]
async fn a_device_is_not_sent_back_to_the_gateway_that_failed_it(pool: PgPool) {
    let w = world(pool).await;
    w.gateway("a").await;
    let (_, token, device) = w.staff("asha@example.com").await;
    let avoiding = |key: &'static str| {
        post(
            "/api/v1/sessions",
            json!({ "device_id": device, "network_id": w.network, "avoid_gateway": key }),
        )
        .with_token(&token)
        .send(&w.app)
    };
    // The only gateway is still better than none.
    let (status, body) = avoiding("a").await;
    assert_eq!(status, StatusCode::OK, "{body}");

    w.gateway("b").await;
    for (dead, other) in [("a", "b"), ("b", "a")].repeat(5) {
        let (_, body) = avoiding(dead).await;
        assert_eq!(body["wireguard"]["peer_public_key"], other);
    }
}

/// A gateway fails and everybody reconnects at once, crossing over in both
/// directions. None of them may be refused for getting in another's way.
#[sqlx::test(migrations = "../../migrations")]
async fn many_devices_can_change_gateway_at_once(pool: PgPool) {
    let w = world(pool).await;
    w.gateway("a").await;
    w.gateway("b").await;
    let mut people = vec![];
    for i in 0..12 {
        let (_, token, device) = w.staff(&format!("u{i}@example.com")).await;
        people.push((token, device));
    }
    for _ in 0..8 {
        let all = people.iter().map(|(t, d)| w.connect(t, *d));
        for (status, body) in futures::future::join_all(all).await {
            assert_eq!(status, StatusCode::OK, "{body}");
        }
    }
    let live = "SELECT COUNT(*) FROM sessions WHERE status = 'active'";
    assert_eq!(w.count(live).await, 12);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_gateway_hands_out_only_its_own_range(pool: PgPool) {
    let w = world(pool).await;
    let (a, b) = (w.gateway("a").await, w.gateway("b").await);
    let set = |id: Uuid, body: Value| {
        post(&format!("/api/v1/admin/gateways/{id}"), body).with_token(&w.admin)
    };
    let pool_a = json!({ "address_pool": "10.88.0.128/25" });
    assert_eq!(set(a, pool_a).send(&w.app).await.0, StatusCode::NO_CONTENT);
    let overlapping = json!({ "address_pool": "10.88.0.192/26" });
    assert_eq!(
        set(b, overlapping).send(&w.app).await.0,
        StatusCode::CONFLICT
    );
    let outside = json!({ "address_pool": "10.99.0.0/24" });
    assert_eq!(
        set(b, outside).send(&w.app).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        set(b, json!({ "draining": true })).send(&w.app).await.0,
        StatusCode::NO_CONTENT
    );
    for i in 0..10 {
        let (_, token, device) = w.staff(&format!("u{i}@example.com")).await;
        let (_, body) = w.connect(&token, device).await;
        let ip = body["session"]["assigned_ip"].as_str().unwrap();
        let last: u8 = ip
            .split('/')
            .next()
            .unwrap()
            .rsplit('.')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        // A slice of the network, not a subnet: its first address is usable.
        assert!(last >= 128, "{ip}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_gateway_is_not_sent_a_configuration_it_already_has(pool: PgPool) {
    let w = world(pool).await;
    let gw = w.gateway("gw").await;
    sqlx::query("UPDATE gateways SET auth_token_hash = $1")
        .bind(vpn10x_control::state::hash_token("gw-token"))
        .execute(&w.pool)
        .await
        .unwrap();
    let beat = |version: i64, skip: bool| {
        let app = w.app.clone();
        async move {
            use tower::ServiceExt;
            let mut request = axum::http::Request::builder()
                .method(Method::POST)
                .uri(format!("/api/v1/gateways/{gw}/heartbeat"))
                .header("authorization", "Bearer gw-token")
                .header("content-type", "application/json");
            if skip {
                request = request.header(vpn10x_types::SKIP_UNCHANGED_HEADER, "1");
            }
            let body = json!({ "peer_count": 0, "config_version": version, "healthy": true });
            app.oneshot(
                request
                    .body(axum::body::Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap()
            .status()
        }
    };
    let current = w.version(gw).await;
    assert_eq!(beat(current, true).await, StatusCode::NO_CONTENT);
    assert_eq!(beat(current - 1, true).await, StatusCode::OK);
    // A gateway from before this existed still gets everything.
    assert_eq!(beat(current, false).await, StatusCode::OK);

    // And a revocation is never "unchanged".
    let (_, token, device) = w.staff("a@example.com").await;
    w.up(&token, device).await;
    let applied = w.version(gw).await;
    w.change(json!({ "kind": "offboard", "emails": ["a@example.com"] }))
        .await;
    assert_eq!(beat(applied, true).await, StatusCode::OK);
}

#[sqlx::test(migrations = "../../migrations")]
async fn onboarding_checks_what_it_is_given(pool: PgPool) {
    let w = world(pool).await;
    let onboard = |emails: Value, groups: Value| {
        w.change(json!({ "kind": "onboard", "emails": emails, "groups": groups }))
    };
    for (emails, groups) in [
        (json!(["not-an-address"]), json!(["staff"])),
        (json!(["a@example.com"]), json!([])),
        (json!(["a@example.com"]), json!(["no-such-group"])),
        (json!([]), json!(["staff"])),
    ] {
        assert_eq!(onboard(emails, groups).await.0, StatusCode::BAD_REQUEST);
    }
    let (status, body) = onboard(json!(["new@example.com"]), json!(["staff"])).await;
    assert_eq!((status, &body[0]["ok"]), (StatusCode::OK, &json!(true)));

    let (_, person) = get("/api/v1/admin/people/new@example.com")
        .with_token(&w.admin)
        .send(&w.app)
        .await;
    assert_eq!(person["groups"], json!(["staff"]));
    assert_eq!(person["networks"], json!(["development"]));

    // Someone who was offboarded is not quietly let back in by being added.
    w.change(json!({ "kind": "offboard", "emails": ["new@example.com"] }))
        .await;
    let (_, body) = onboard(json!(["new@example.com"]), json!(["staff"])).await;
    assert_eq!(body[0]["ok"], false);
}

#[sqlx::test(migrations = "../../migrations")]
async fn people_are_searched_and_paged(pool: PgPool) {
    let w = world(pool).await;
    for i in 0..60 {
        user_with_token(&w.pool, &format!("p{i:02}_x@example.com"), "member").await;
    }
    let page = |query: &'static str| {
        get(&format!("/api/v1/admin/people?{query}"))
            .with_token(&w.admin)
            .send(&w.app)
    };
    let (_, first) = page("limit=50").await;
    let (_, second) = page("limit=50&offset=50").await;
    assert_eq!(first["total"], 61);
    assert_eq!(first["items"].as_array().unwrap().len(), 50);
    assert_eq!(second["items"].as_array().unwrap().len(), 11);
    // Wildcards in a search are characters, not wildcards.
    assert_eq!(page("search=%25").await.1["total"], 0);
    assert_eq!(page("search=p01_").await.1["total"], 1);
    assert_eq!(page("status=nonsense").await.0, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../../migrations")]
async fn signing_out_ends_the_credential(pool: PgPool) {
    let w = world(pool).await;
    let (_, token) = user_with_token(&w.pool, "a@example.com", "member").await;
    let out = post("/api/v1/sign-out", json!({}))
        .with_token(&token)
        .send(&w.app)
        .await;
    assert_eq!(out.0, StatusCode::NO_CONTENT);
    let again = post("/api/v1/sign-out", json!({}))
        .with_token(&token)
        .send(&w.app)
        .await;
    assert_eq!(again.0, StatusCode::UNAUTHORIZED);
}

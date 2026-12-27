//! Following the OpsAPI workspace, against a stand-in that answers as OpsAPI
//! does. Most of these are about what must *not* happen: a bad answer from the
//! directory cutting people off.

mod common;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::{routing::get as route_get, Json, Router};
use common::*;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use uuid::Uuid;
use vpn10x_control::config::{DirectorySyncConfig, OpsApiConfig};
use vpn10x_control::services::directory;
use vpn10x_control::state::AppState;

#[derive(Default)]
struct Directory {
    members: Vec<Value>,
    /// Lie about how many there are.
    total: Option<usize>,
    down: bool,
}

type Shared = Arc<Mutex<Directory>>;

async fn users(
    State(dir): State<Shared>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    let dir = dir.lock().unwrap();
    if dir.down {
        return Err(StatusCode::BAD_GATEWAY);
    }
    if headers.get("authorization").and_then(|h| h.to_str().ok()) != Some("Bearer opsk_test") {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let size: usize = q["per_page"].parse().unwrap();
    let page: usize = q["page"].parse().unwrap();
    let rows: Vec<Value> = dir
        .members
        .iter()
        .skip((page - 1) * size)
        .take(size)
        .cloned()
        .collect();
    let total = dir.total.unwrap_or(dir.members.len());
    // As Lua's JSON encoder does it.
    let data = if rows.is_empty() {
        json!({})
    } else {
        json!(rows)
    };
    Ok(Json(json!({ "data": data, "total": total })))
}

fn member(n: u128, email: &str, roles: &[&str]) -> Value {
    json!({
        "id": Uuid::from_u128(n), "uuid": Uuid::from_u128(n), "email": email,
        "first_name": "P", "last_name": n.to_string(), "active": true, "is_owner": false,
        "member_status": "active",
        "roles": roles.iter().map(|r| json!({ "role_name": r })).collect::<Vec<_>>(),
    })
}

fn crowd(n: u128) -> Vec<Value> {
    (1..=n)
        .map(|i| member(i, &format!("p{i}@example.com"), &[]))
        .collect()
}

struct World {
    state: AppState,
    app: Router,
    pool: PgPool,
    dir: Shared,
    admin: String,
}

async fn world(pool: PgPool, configure: impl FnOnce(&mut OpsApiConfig)) -> World {
    let dir = Shared::default();
    let service = Router::new()
        .route("/api/v2/users", route_get(users))
        .with_state(dir.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });

    let mut opsapi = OpsApiConfig {
        url,
        namespace: "acme".into(),
        api_key: "opsk_test".into(),
        verify_on_connect: false,
        allowed_roles: vec![],
        sync: DirectorySyncConfig {
            enabled: true,
            ..Default::default()
        },
    };
    configure(&mut opsapi);
    let mut config = test_config();
    config.identity.opsapi = Some(opsapi);
    let state = AppState::with_pool(config, pool.clone());
    state.bootstrap().await.unwrap();
    let (_, admin) = user_with_token(&pool, "admin@example.com", "admin").await;
    World {
        app: vpn10x_control::routes::router(state.clone()),
        state,
        pool,
        dir,
        admin,
    }
}

impl World {
    fn set(&self, members: Vec<Value>) {
        self.dir.lock().unwrap().members = members;
    }
    async fn active(&self) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE active AND external_id IS NOT NULL")
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
    async fn call(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        post(uri, body)
            .with_token(&self.admin)
            .send(&self.app)
            .await
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn joiners_and_leavers_follow_the_workspace(pool: PgPool) {
    let w = world(pool, |_| {}).await;
    // More than one page.
    w.set(crowd(1203));
    let report = directory::sync(&w.state).await.unwrap();
    assert_eq!((report.members, report.added), (1203, 1203));

    let mut fewer = crowd(1203);
    fewer.truncate(1200);
    w.set(fewer);
    let report = directory::sync(&w.state).await.unwrap();
    assert_eq!((report.disabled, report.held_removals), (3, None));
    assert_eq!(w.active().await, 1200);

    // Back again: restored, because it was the directory that removed them.
    w.set(crowd(1203));
    let report = directory::sync(&w.state).await.unwrap();
    assert_eq!((report.added, report.restored), (0, 3));
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_bad_answer_changes_nothing(pool: PgPool) {
    let w = world(pool, |_| {}).await;
    w.set(crowd(40));
    directory::sync(&w.state).await.unwrap();

    w.dir.lock().unwrap().down = true;
    assert!(directory::sync(&w.state).await.is_err());
    w.dir.lock().unwrap().down = false;
    // A listing shorter than it claims to be.
    w.set(crowd(38));
    w.dir.lock().unwrap().total = Some(40);
    assert!(directory::sync(&w.state).await.is_err());
    // An empty one.
    w.set(vec![]);
    w.dir.lock().unwrap().total = None;
    assert!(directory::sync(&w.state).await.is_err());
    // Everybody in every workspace, as an older OpsAPI answers.
    let mut everyone = crowd(80);
    for row in &mut everyone {
        row.as_object_mut().unwrap().remove("member_status");
    }
    w.set(everyone);
    assert!(directory::sync(&w.state).await.is_err());
    assert_eq!(w.active().await, 40);

    let (_, overview) = get("/api/v1/admin/overview")
        .with_token(&w.admin)
        .send(&w.app)
        .await;
    assert_eq!(overview["directory"]["status"], "failed");
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_mass_departure_waits_for_an_administrator(pool: PgPool) {
    let w = world(pool, |_| {}).await;
    w.set(crowd(100));
    directory::sync(&w.state).await.unwrap();
    w.set(crowd(60));
    let report = directory::sync(&w.state).await.unwrap();
    assert_eq!((report.disabled, report.held_removals), (0, Some(40)));
    assert_eq!(w.active().await, 100);

    // Approval is for the number shown, not for whatever it has become.
    let uri = "/api/v1/admin/directory/sync";
    assert_eq!(
        w.call(uri, json!({ "approve_removals": 90 })).await.0,
        StatusCode::CONFLICT
    );
    w.set(crowd(50));
    let (_, body) = w.call(uri, json!({ "approve_removals": 40 })).await;
    assert_eq!(body["held_removals"], 50);
    assert_eq!(w.active().await, 100);
    let (status, body) = w.call(uri, json!({ "approve_removals": 50 })).await;
    assert_eq!((status, &body["disabled"]), (StatusCode::OK, &json!(50)));
    assert_eq!(w.active().await, 50);

    // And is spent once used.
    w.set(crowd(25));
    let report = directory::sync(&w.state).await.unwrap();
    assert_eq!(report.held_removals, Some(25));
}

#[sqlx::test(migrations = "../../migrations")]
async fn an_administrators_decision_outlasts_the_directory(pool: PgPool) {
    let w = world(pool, |_| {}).await;
    w.set(crowd(3));
    directory::sync(&w.state).await.unwrap();
    w.call(
        "/api/v1/admin/changes",
        json!({ "kind": "offboard", "emails": ["p1@example.com"] }),
    )
    .await;
    directory::sync(&w.state).await.unwrap();
    assert_eq!(w.active().await, 2);
}

/// Someone who can edit addresses in OpsAPI must not become a VPN
/// administrator by giving a colleague the administrator's address.
#[sqlx::test(migrations = "../../migrations")]
async fn the_directory_cannot_take_over_an_administrator(pool: PgPool) {
    let w = world(pool, |_| {}).await;
    w.set(vec![member(1, "admin@example.com", &[])]);
    let report = directory::sync(&w.state).await.unwrap();
    assert_eq!((report.added, report.conflicts), (0, 1));
    let linked: Option<String> =
        sqlx::query_scalar("SELECT external_id FROM users WHERE email = 'admin@example.com'")
            .fetch_one(&w.pool)
            .await
            .unwrap();
    assert_eq!(linked, None);
}

#[sqlx::test(migrations = "../../migrations")]
async fn access_promised_in_advance_starts_when_they_join(pool: PgPool) {
    let w = world(pool, |_| {}).await;
    w.set(crowd(2));
    directory::sync(&w.state).await.unwrap();
    sqlx::query("INSERT INTO groups (name) VALUES ('staff')")
        .execute(&w.pool)
        .await
        .unwrap();
    let (_, body) = w
        .call(
            "/api/v1/admin/changes",
            json!({ "kind": "onboard", "emails": ["p3@example.com"], "groups": ["staff"] }),
        )
        .await;
    assert_eq!(body[0]["ok"], true);
    assert_eq!(w.active().await, 2);

    w.set(crowd(3));
    let report = directory::sync(&w.state).await.unwrap();
    assert_eq!(report.pending_applied, 1);
    let (_, person) = get("/api/v1/admin/people/p3@example.com")
        .with_token(&w.admin)
        .send(&w.app)
        .await;
    assert_eq!(person["groups"], json!(["staff"]));
}

#[sqlx::test(migrations = "../../migrations")]
async fn roles_decide_who_is_admitted_and_which_groups_they_get(pool: PgPool) {
    let w = world(pool, |c| {
        c.allowed_roles = vec!["vpn-user".into()];
        c.sync.role_groups = [("engineer".to_string(), vec!["engineering".to_string()])].into();
    })
    .await;
    w.set(vec![
        member(1, "a@example.com", &["vpn-user", "Engineer"]),
        member(2, "b@example.com", &["vpn-user"]),
        member(3, "c@example.com", &["engineer"]),
    ]);
    directory::sync(&w.state).await.unwrap();
    assert_eq!(w.active().await, 2);
    let groups = || async {
        let (_, p) = get("/api/v1/admin/people/a@example.com")
            .with_token(&w.admin)
            .send(&w.app)
            .await;
        p["groups"].clone()
    };
    assert_eq!(groups().await, json!(["engineering"]));

    // The group is the directory's: changing it here would only be undone.
    let (status, _) = w
        .call(
            "/api/v1/admin/changes",
            json!({ "kind": "change_groups", "emails": ["b@example.com"], "add": ["engineering"] }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    w.set(vec![
        member(1, "a@example.com", &["vpn-user"]),
        member(2, "b@example.com", &["vpn-user"]),
    ]);
    directory::sync(&w.state).await.unwrap();
    assert_eq!(groups().await, json!([]));
}

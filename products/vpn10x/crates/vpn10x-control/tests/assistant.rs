//! The assistant, against canned Claude API replies: what it is sent, what it
//! may cause, and what happens when the API misbehaves.

mod common;

use anthropic::transport::mock::{InstantSleep, MockHttpClient};
use axum::http::StatusCode;
use axum::Router;
use common::*;
use serde_json::{json, Value};
use sqlx::PgPool;
use vpn10x_control::state::AppState;

struct World {
    app: Router,
    pool: PgPool,
    claude: MockHttpClient,
    admin: String,
}

async fn world(pool: PgPool) -> World {
    let claude = MockHttpClient::new();
    let mut config = test_config();
    config.assistant.enabled = true;
    config.assistant.daily_messages = 5;
    let mut state = AppState::with_pool(config, pool.clone());
    state.assistant = Some(
        anthropic::Client::builder()
            .api_key("sk-test")
            .max_retries(0)
            .http_client(claude.clone())
            .async_sleep(InstantSleep::new())
            .build()
            .unwrap(),
    );
    state.bootstrap().await.unwrap();
    let (_, admin) = user_with_token(&pool, "admin@example.com", "admin").await;
    user_with_token(&pool, "alice@example.com", "member").await;
    sqlx::query("INSERT INTO groups (name) VALUES ('staff')")
        .execute(&pool)
        .await
        .unwrap();
    World {
        app: vpn10x_control::routes::router(state),
        pool,
        claude,
        admin,
    }
}

fn reply(stop: &str, content: Value) -> Value {
    json!({
        "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-6",
        "content": content, "stop_reason": stop, "stop_sequence": null,
        "usage": { "input_tokens": 1, "output_tokens": 1 },
    })
}

fn says(text: &str) -> Value {
    reply("end_turn", json!([{ "type": "text", "text": text }]))
}

fn calls(name: &str, input: Value) -> Value {
    reply(
        "tool_use",
        json!([
            { "type": "thinking", "thinking": "", "signature": "sig-1" },
            { "type": "tool_use", "id": "toolu_1", "name": name, "input": input },
        ]),
    )
}

impl World {
    async fn say(&self, conversation: Option<&Value>, message: &str) -> (StatusCode, Value) {
        post(
            "/api/v1/assistant/messages",
            json!({ "conversation_id": conversation, "message": message }),
        )
        .with_token(&self.admin)
        .send(&self.app)
        .await
    }

    async fn decide(&self, token: &str, id: &Value, what: &str) -> (StatusCode, Value) {
        let id = id.as_str().unwrap();
        post(&format!("/api/v1/assistant/actions/{id}/{what}"), json!({}))
            .with_token(token)
            .send(&self.app)
            .await
    }

    async fn alice_is_active(&self) -> bool {
        sqlx::query_scalar("SELECT active FROM users WHERE email = 'alice@example.com'")
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn propose_offboarding_alice(&self) -> Value {
        self.claude
            .push_json(
                200,
                calls(
                    "propose_offboard",
                    json!({ "emails": ["alice@example.com"] }),
                ),
            )
            .push_json(200, says("I have proposed offboarding Alice."));
        let (status, body) = self.say(None, "offboard alice").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn nothing_happens_until_the_administrator_confirms(pool: PgPool) {
    let w = world(pool).await;
    let body = w.propose_offboarding_alice().await;
    let proposal = &body["proposals"][0];
    assert_eq!(
        proposal["summary"],
        "Take away all VPN access from alice@example.com and end their tunnels now"
    );
    assert!(w.alice_is_active().await);

    // Not another administrator, and not a member.
    let (_, other) = user_with_token(&w.pool, "other@example.com", "admin").await;
    let (_, member) = user_with_token(&w.pool, "m@example.com", "member").await;
    assert_eq!(
        w.decide(&other, &proposal["id"], "confirm").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        w.decide(&member, &proposal["id"], "confirm").await.0,
        StatusCode::FORBIDDEN
    );
    assert!(w.alice_is_active().await);

    let (status, done) = w.decide(&w.admin, &proposal["id"], "confirm").await;
    assert_eq!((status, &done["status"]), (StatusCode::OK, &json!("done")));
    assert!(!w.alice_is_active().await);
    // Once.
    assert_eq!(
        w.decide(&w.admin, &proposal["id"], "confirm").await.0,
        StatusCode::CONFLICT
    );
    let via: String = sqlx::query_scalar(
        "SELECT details->>'via' FROM audit_events WHERE action = 'user.disable' \
         AND actor_id = 'admin@example.com'",
    )
    .fetch_one(&w.pool)
    .await
    .unwrap();
    assert_eq!(via, "assistant");
}

#[sqlx::test(migrations = "../../migrations")]
async fn rejected_and_stale_proposals_cannot_be_confirmed(pool: PgPool) {
    let w = world(pool).await;
    let first = w.propose_offboarding_alice().await["proposals"][0]["id"].clone();
    assert_eq!(
        w.decide(&w.admin, &first, "reject").await.0,
        StatusCode::NO_CONTENT
    );
    let second = w.propose_offboarding_alice().await["proposals"][0]["id"].clone();
    sqlx::query("UPDATE assistant_actions SET expires_at = NOW() - INTERVAL '1 second'")
        .execute(&w.pool)
        .await
        .unwrap();
    for id in [first, second] {
        assert_eq!(
            w.decide(&w.admin, &id, "confirm").await.0,
            StatusCode::CONFLICT
        );
    }
    assert!(w.alice_is_active().await);
}

#[sqlx::test(migrations = "../../migrations")]
async fn history_is_replayed_unaltered_and_learns_what_was_decided(pool: PgPool) {
    let w = world(pool).await;
    let body = w.propose_offboarding_alice().await;
    w.decide(&w.admin, &body["proposals"][0]["id"], "confirm")
        .await;
    w.claude.push_json(200, says("Yes, that is done."));
    let (status, _) = w.say(Some(&body["conversation_id"]), "is it done?").await;
    assert_eq!(status, StatusCode::OK);

    let requests: Vec<Value> = w.claude.requests().iter().map(|r| r.json()).collect();
    assert_eq!(requests.len(), 3);
    // Append-only: each request starts with exactly the one before it, thinking
    // included. The API refuses a conversation whose past has been edited.
    for pair in requests.windows(2) {
        let (before, after) = (
            pair[0]["messages"].as_array().unwrap(),
            pair[1]["messages"].as_array().unwrap(),
        );
        assert_eq!(&after[..before.len()], &before[..]);
        for part in ["system", "tools", "model"] {
            assert_eq!(pair[0][part], pair[1][part], "{part}");
        }
    }
    assert_eq!(
        requests[1]["messages"][1]["content"][0]["signature"],
        "sig-1"
    );
    let last = requests[2]["messages"].as_array().unwrap().last().unwrap();
    assert!(last.to_string().contains("Confirmed by the administrator"));
    assert_eq!(requests[0]["fallbacks"], "default");
    assert_eq!(requests[0]["output_config"]["effort"], "medium");
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_mistaken_tool_call_goes_back_to_the_model_not_to_the_database(pool: PgPool) {
    let w = world(pool).await;
    w.claude
        .push_json(
            200,
            calls(
                "propose_onboard",
                json!({ "emails": ["b@example.com"], "groups": ["ghosts"] }),
            ),
        )
        .push_json(
            200,
            calls("make_admin", json!({ "email": "alice@example.com" })),
        )
        .push_json(200, says("There is no such group."));
    let (status, body) = w.say(None, "add b to ghosts").await;
    assert_eq!((status, &body["proposals"]), (StatusCode::OK, &json!([])));
    let requests = w.claude.requests();
    let results = requests[2].json()["messages"].to_string();
    assert!(results.contains("there is no group called 'ghosts'"));
    assert!(results.contains("there is no such tool"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_failed_turn_leaves_no_trace_and_can_be_retried(pool: PgPool) {
    let w = world(pool).await;
    w.claude.push_json(200, says("Hello."));
    let (_, body) = w.say(None, "hello").await;
    let conversation = &body["conversation_id"];

    // Fails after proposing something, in three ways.
    for failure in [
        (
            529,
            json!({ "type": "error", "error": { "type": "overloaded_error", "message": "x" } }),
        ),
        (
            200,
            reply(
                "max_tokens",
                json!([{ "type": "text", "text": "I have prop" }]),
            ),
        ),
        (200, reply("refusal", json!([]))),
    ] {
        w.claude
            .push_json(
                200,
                calls(
                    "propose_offboard",
                    json!({ "emails": ["alice@example.com"] }),
                ),
            )
            .push_json(failure.0, failure.1);
        let (status, body) = w.say(Some(conversation), "offboard alice").await;
        assert!(!status.is_success(), "{body}");
    }
    let (actions, turns): (i64, i32) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM assistant_actions), turns FROM assistant_conversations",
    )
    .fetch_one(&w.pool)
    .await
    .unwrap();
    assert_eq!((actions, turns), (0, 1));

    w.claude.push_json(200, says("Still here."));
    assert_eq!(w.say(Some(conversation), "hello?").await.0, StatusCode::OK);
    // That was the fifth message, and five is the limit here.
    assert_eq!(
        w.say(Some(conversation), "hello?").await.0,
        StatusCode::CONFLICT
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn conversations_are_private_and_the_assistant_is_optional(pool: PgPool) {
    let w = world(pool.clone()).await;
    w.claude.push_json(200, says("Hello."));
    let (_, body) = w.say(None, "hello").await;
    let (_, other) = user_with_token(&w.pool, "other@example.com", "admin").await;
    let (status, _) = post(
        "/api/v1/assistant/messages",
        json!({ "conversation_id": body["conversation_id"], "message": "what did they ask?" }),
    )
    .with_token(&other)
    .send(&w.app)
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let off = app(pool).await;
    let (status, _) = post("/api/v1/assistant/messages", json!({ "message": "hi" }))
        .with_token(&w.admin)
        .send(&off)
        .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let (_, me) = get("/api/v1/admin/me")
        .with_token(&w.admin)
        .send(&off)
        .await;
    assert_eq!(me["assistant"], false);
}

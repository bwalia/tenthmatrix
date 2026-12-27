//! What the dashboard and the assistant use. Every handler takes `AdminUser`,
//! except signing out, which is anyone's to do.

use crate::auth::{AdminUser, AuthUser};
use crate::error::{AppError, AppResult};
use crate::services::access::{self, Actor, Change, Outcome, PeopleQuery};
use crate::services::assistant;
use crate::services::audit::{AuditEntry, AuditService};
use crate::services::{directory, reconciler};
use crate::state::{hash_token, AppState};
use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    Json,
};
use ipnetwork::IpNetwork;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Serialize)]
pub struct Me {
    pub email: String,
    pub product: String,
    pub assistant: bool,
    pub opsapi: Option<String>,
}

pub async fn me(State(state): State<AppState>, admin: AdminUser) -> Json<Me> {
    Json(Me {
        email: admin.email.clone(),
        product: state.config.product.display_name.clone(),
        assistant: state.assistant.is_some(),
        opsapi: state
            .config
            .identity
            .opsapi
            .as_ref()
            .map(|o| o.namespace.clone()),
    })
}

/// End this sign-in. The credential stops working; it is not merely forgotten.
pub async fn sign_out(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
) -> AppResult<StatusCode> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or(AppError::Unauthorized)?;
    sqlx::query("DELETE FROM access_tokens WHERE token_hash = $1 AND user_id = $2")
        .bind(hash_token(token))
        .bind(user.user_id)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn overview(
    State(state): State<AppState>,
    _admin: AdminUser,
) -> AppResult<Json<access::Overview>> {
    Ok(Json(access::overview(&state).await?))
}

pub async fn people(
    State(state): State<AppState>,
    _admin: AdminUser,
    Query(query): Query<PeopleQuery>,
) -> AppResult<Json<access::People>> {
    Ok(Json(access::people(&state, &query).await?))
}

pub async fn person(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(email): Path<String>,
) -> AppResult<Json<access::PersonDetail>> {
    Ok(Json(access::person(&state, &email).await?))
}

#[derive(Deserialize)]
pub struct EventsQuery {
    pub action: Option<String>,
    pub decision: Option<String>,
    pub limit: Option<i64>,
}

pub async fn events(
    State(state): State<AppState>,
    _admin: AdminUser,
    Query(q): Query<EventsQuery>,
) -> AppResult<Json<Vec<access::Event>>> {
    Ok(Json(
        access::events(
            &state,
            None,
            q.action.as_deref(),
            q.decision.as_deref(),
            q.limit.unwrap_or(100),
        )
        .await?,
    ))
}

pub async fn change(
    State(state): State<AppState>,
    admin: AdminUser,
    Json(change): Json<Change>,
) -> AppResult<Json<Vec<Outcome>>> {
    let actor = Actor::new(&admin, "dashboard");
    // Detached, so closing the page does not stop a bulk change halfway.
    let outcomes = tokio::spawn(async move { change.apply(&state, &actor).await })
        .await
        .map_err(|e| AppError::Internal(e.into()))??;
    Ok(Json(outcomes))
}

#[derive(Deserialize)]
pub struct GatewayChange {
    pub draining: Option<bool>,
    pub capacity: Option<i32>,
    /// Empty clears it.
    pub address_pool: Option<String>,
}

pub async fn gateway(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<Uuid>,
    Json(body): Json<GatewayChange>,
) -> AppResult<StatusCode> {
    if body.capacity.is_some_and(|c| c < 1) {
        return Err(AppError::bad_request("capacity must be at least 1"));
    }
    let row: Option<(String, Option<Uuid>, Option<IpNetwork>)> = sqlx::query_as(
        "SELECT g.name, g.network_id, n.cidr FROM gateways g \
         LEFT JOIN networks n ON n.id = g.network_id WHERE g.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    let (name, network_id, cidr) = row.ok_or(AppError::NotFound)?;
    let pool: Option<IpNetwork> = match body.address_pool.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(text) => {
            let pool: IpNetwork = text
                .parse()
                .map_err(|_| AppError::bad_request("address_pool must be a CIDR"))?;
            let pool = IpNetwork::new(pool.network(), pool.prefix())
                .map_err(|_| AppError::bad_request("address_pool must be a CIDR"))?;
            let inside =
                cidr.is_some_and(|c| c.contains(pool.network()) && pool.prefix() >= c.prefix());
            if !inside {
                return Err(AppError::bad_request(
                    "address_pool must lie inside the gateway's network",
                ));
            }
            let taken: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM gateways WHERE network_id = $1 AND id <> $2 \
                 AND address_pool && $3)",
            )
            .bind(network_id)
            .bind(id)
            .bind(pool)
            .fetch_one(&state.db)
            .await?;
            if taken {
                return Err(AppError::Conflict(
                    "address_pool overlaps another gateway's".into(),
                ));
            }
            Some(pool)
        }
    };
    sqlx::query(
        "UPDATE gateways SET draining = COALESCE($2, draining), capacity = COALESCE($3, capacity), \
         address_pool = CASE WHEN $4 THEN $5 ELSE address_pool END, updated_at = NOW() \
         WHERE id = $1",
    )
    .bind(id)
    .bind(body.draining)
    .bind(body.capacity)
    .bind(body.address_pool.is_some())
    .bind(pool)
    .execute(&state.db)
    .await?;
    AuditService::new(state)
        .record(
            AuditEntry::new("gateway.update")
                .decision("allow")
                .by_user(admin.user_id, &admin.email)
                .resource(name)
                .details(serde_json::json!({
                    "draining": body.draining,
                    "capacity": body.capacity,
                    "address_pool": body.address_pool,
                })),
        )
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, Default)]
pub struct SyncRequest {
    /// Go ahead with this many removals that were held back. It must be the
    /// number the administrator was shown, so approving 40 never removes 4,000.
    pub approve_removals: Option<i32>,
}

pub async fn sync(
    State(state): State<AppState>,
    admin: AdminUser,
    Json(body): Json<SyncRequest>,
) -> AppResult<Json<directory::SyncReport>> {
    if let Some(count) = body.approve_removals {
        let approved = sqlx::query(
            "UPDATE directory_sync SET approved_removals = $1 WHERE held_removals = $1",
        )
        .bind(count)
        .execute(&state.db)
        .await?
        .rows_affected();
        if approved == 0 {
            return Err(AppError::Conflict(
                "the number of held removals has changed; look again".into(),
            ));
        }
        AuditService::new(state.clone())
            .record(
                AuditEntry::new("directory.removals_approved")
                    .decision("allow")
                    .by_user(admin.user_id, &admin.email)
                    .details(serde_json::json!({ "removals": count })),
            )
            .await?;
    }
    let report =
        tokio::spawn(async move { reconciler::exclusively(&state, directory::sync(&state)).await })
            .await
            .map_err(|e| AppError::Internal(e.into()))??;
    report
        .map(Json)
        .ok_or_else(|| AppError::Conflict("a sync is already running; try again shortly".into()))
}

#[derive(Deserialize)]
pub struct MessageRequest {
    pub conversation_id: Option<Uuid>,
    pub message: String,
}

pub async fn assistant_message(
    State(state): State<AppState>,
    admin: AdminUser,
    Json(body): Json<MessageRequest>,
) -> AppResult<Json<assistant::Reply>> {
    let actor = Actor::new(&admin, "assistant");
    Ok(Json(
        assistant::send(&state, &actor, body.conversation_id, &body.message).await?,
    ))
}

pub async fn assistant_confirm(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<assistant::Proposal>> {
    let actor = Actor::new(&admin, "assistant");
    Ok(Json(assistant::confirm(&state, &actor, id).await?))
}

pub async fn assistant_reject(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    assistant::reject(&state, &Actor::new(&admin, "assistant"), id).await?;
    Ok(StatusCode::NO_CONTENT)
}

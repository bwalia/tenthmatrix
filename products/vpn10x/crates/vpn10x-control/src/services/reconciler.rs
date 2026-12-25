//! The work nobody should have to do by hand: ending what has expired, clearing
//! up, and following the directory.
//!
//! Every replica runs this loop and a database lock lets one of them act, so it
//! needs no leader election and survives any replica going away.

use crate::error::AppResult;
use crate::services::{directory, sessions};
use crate::state::AppState;
use std::time::Duration;
use uuid::Uuid;

const TICK: Duration = Duration::from_secs(15);
const LOCK: &str = "vpn10x_reconciler";

pub fn spawn(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(TICK);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            if let Err(e) = tick(&state).await {
                metrics::counter!("vpn10x_reconciler_errors_total").increment(1);
                tracing::error!(error = %e, "reconciler pass failed; retrying");
            }
        }
    })
}

/// Run `work` if no other replica is already doing so. `None` means one is.
pub async fn exclusively<T, F>(state: &AppState, work: F) -> AppResult<Option<T>>
where
    F: std::future::Future<Output = AppResult<T>>,
{
    let mut conn = state.db.acquire().await?;
    // A session lock dies with its connection. Closing the connection rather
    // than returning it to the pool means a cancelled or panicking pass cannot
    // leave the lock held.
    conn.close_on_drop();
    let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtext($1))")
        .bind(LOCK)
        .fetch_one(&mut *conn)
        .await?;
    if !locked {
        return Ok(None);
    }
    let result = work.await;
    conn.close().await?;
    result.map(Some)
}

pub async fn tick(state: &AppState) -> AppResult<()> {
    exclusively(state, pass(state)).await?;
    Ok(())
}

async fn pass(state: &AppState) -> AppResult<()> {
    // Gateways expire their own sessions on every heartbeat; this covers the
    // ones whose gateway has stopped calling in.
    let mut tx = state.db.begin().await?;
    let due: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM sessions WHERE status = 'active' AND expires_at <= NOW() \
         ORDER BY expires_at LIMIT 5000 FOR UPDATE SKIP LOCKED",
    )
    .fetch_all(&mut *tx)
    .await?;
    sessions::end_sessions(&mut tx, &due, "expired").await?;
    tx.commit().await?;

    // Policies can change by API, by GitOps or in another replica. Whatever the
    // route, sessions they no longer allow end here at the latest.
    let mut tx = state.db.begin().await?;
    let ended = sessions::end_unentitled(&mut tx, None).await?;
    tx.commit().await?;
    if ended > 0 {
        tracing::info!(ended, "ended sessions no longer allowed by policy");
    }

    for cleanup in [
        "DELETE FROM access_tokens WHERE expires_at < NOW() - INTERVAL '1 day'",
        "DELETE FROM oidc_auth_states WHERE expires_at < NOW()",
        "DELETE FROM oidc_cli_exchanges WHERE expires_at < NOW()",
        "DELETE FROM pending_access WHERE expires_at < NOW()",
        "DELETE FROM assistant_conversations WHERE updated_at < NOW() - INTERVAL '90 days'",
    ] {
        sqlx::query(cleanup).execute(&state.db).await?;
    }

    let active: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE status = 'active'")
        .fetch_one(&state.db)
        .await?;
    metrics::gauge!("vpn10x_active_sessions").set(active as f64);

    if let Some(opsapi) = &state.config.identity.opsapi {
        if opsapi.sync.enabled {
            let due: bool = sqlx::query_scalar(
                "SELECT last_attempt_at IS NULL \
                 OR last_attempt_at < NOW() - make_interval(secs => $1) FROM directory_sync",
            )
            .bind(opsapi.sync.interval_secs as f64)
            .fetch_one(&state.db)
            .await?;
            if due {
                // Already recorded and logged; the rest of the pass is done.
                let _ = directory::sync(state).await;
            }
        }
    }
    Ok(())
}

//! Keeping VPN10x's people in step with the OpsAPI workspace.
//!
//! OpsAPI is where an organisation manages who works there. This copies that
//! decision here: someone who joins the workspace gets an account (and any
//! access promised to them in advance), someone who leaves or is deactivated
//! loses theirs, tunnels included, without anyone having to remember the VPN.
//!
//! Three things it will not do:
//!
//! * **Act on half an answer.** Removing people is driven by absence, so a
//!   truncated or inconsistent listing would read as mass departure. The whole
//!   workspace must be read, and must add up, before anything changes.
//! * **Cut off implausibly many people at once.** Past a threshold it stops and
//!   asks an administrator, who approves that number.
//! * **Undo an administrator.** It restores only accounts it disabled itself.
//!
//! `GET /api/v2/users` lists the active members of the workspace the API key
//! belongs to, 500 to a page, so ten thousand people are twenty requests.

use crate::config::OpsApiConfig;
use crate::error::{AppError, AppResult};
use crate::services::audit::{self, AuditEntry};
use crate::services::sessions;
use crate::services::users::{self, DisabledBy};
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;
use uuid::Uuid;

const PAGE: usize = 500;
/// 200,000 people. A listing that has not ended by here is not going to.
const MAX_PAGES: usize = 400;
const TIMEOUT: Duration = Duration::from_secs(30);

/// The service name directory changes are attributed to in the audit log.
const ACTOR: &str = "directory-sync";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Member {
    uuid: String,
    email: String,
    name: Option<String>,
    active: bool,
    roles: Vec<String>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncReport {
    pub members: usize,
    pub added: usize,
    pub restored: usize,
    pub disabled: usize,
    pub pending_applied: usize,
    /// Set when removals were held back for an administrator to approve.
    pub held_removals: Option<usize>,
    /// Members left alone because their address belongs to an account that
    /// cannot be linked automatically.
    pub conflicts: usize,
}

/// Read the whole workspace, or fail.
async fn fetch_members(state: &AppState, config: &OpsApiConfig) -> AppResult<Vec<Member>> {
    #[derive(Deserialize)]
    struct Page {
        data: Value,
        total: usize,
    }

    let mut members: BTreeMap<String, Member> = BTreeMap::new();
    let mut total = 0;
    for page in 1..=MAX_PAGES {
        let response = state
            .http
            .get(format!(
                "{}/api/v2/users?per_page={PAGE}&page={page}&order_by=id&order_dir=asc",
                config.url.trim_end_matches('/')
            ))
            .bearer_auth(&config.api_key)
            // OpsAPI refuses a key presented with another workspace's slug, so
            // a key for the wrong workspace fails here rather than supplying a
            // different company's staff list.
            .header("X-Namespace-Slug", &config.namespace)
            .timeout(TIMEOUT)
            .send()
            .await
            .map_err(|e| AppError::Unavailable(format!("OpsAPI could not be reached: {e}")))?;
        let status = response.status();
        if !status.is_success() {
            return Err(AppError::Unavailable(format!(
                "OpsAPI user listing answered {status}; identity.opsapi.api_key must belong to \
                 the `{}` workspace and carry the `users` scope",
                config.namespace
            )));
        }
        let body: Page = response
            .json()
            .await
            .map_err(|e| AppError::Unavailable(format!("OpsAPI user listing: {e}")))?;
        total = body.total;
        // Lua encodes an empty list as `{}`.
        let rows = body.data.as_array().cloned().unwrap_or_default();
        let received = rows.len();
        for row in &rows {
            // An OpsAPI from before listings were confined to one workspace
            // returns everybody in every workspace, and lacks this field.
            if row.get("member_status").and_then(Value::as_str) != Some("active") {
                return Err(AppError::Unavailable(
                    "OpsAPI's user listing is not limited to active members of the workspace; \
                     upgrade OpsAPI before using directory sync"
                        .into(),
                ));
            }
            let member = parse_member(row).ok_or_else(|| {
                AppError::Unavailable("OpsAPI listed a user without a uuid or email".into())
            })?;
            members.insert(member.uuid.clone(), member);
        }
        if received < PAGE {
            break;
        }
    }
    // Someone joining or leaving mid-read shifts the pages. Not an error worth
    // guessing about: the next run reads a settled list.
    if members.len() != total {
        return Err(AppError::Unavailable(format!(
            "OpsAPI said the workspace has {total} members but listed {}; nothing was changed",
            members.len()
        )));
    }
    if members.is_empty() {
        return Err(AppError::Unavailable(
            "OpsAPI listed an empty workspace; nothing was changed".into(),
        ));
    }
    Ok(members.into_values().collect())
}

fn parse_member(row: &Value) -> Option<Member> {
    let text = |key: &str| row.get(key).and_then(Value::as_str).map(str::trim);
    let uuid = Uuid::parse_str(text("uuid")?).ok()?.to_string();
    let email = text("email")?.to_ascii_lowercase();
    if email.is_empty() {
        return None;
    }
    let name = [text("first_name"), text("last_name")]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut roles: Vec<String> = row
        .get("roles")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| r.get("role_name").and_then(Value::as_str))
        .map(str::to_ascii_lowercase)
        .collect();
    if row.get("is_owner").and_then(Value::as_bool) == Some(true) {
        roles.push("owner".into());
    }
    Some(Member {
        uuid,
        email,
        name: (!name.is_empty()).then_some(name),
        // Fail closed: only an explicit yes counts.
        active: row.get("active").and_then(Value::as_bool) == Some(true),
        roles,
    })
}

/// How many people a sync may cut off without asking.
fn removal_limit(config: &OpsApiConfig, current: usize) -> usize {
    (current * config.sync.max_removal_percent as usize / 100).max(config.sync.min_removal_limit)
}

/// One full synchronisation. The caller holds the reconciler's lock.
pub async fn sync(state: &AppState) -> AppResult<SyncReport> {
    let Some(config) = state.config.identity.opsapi.clone() else {
        return Err(AppError::bad_request("OpsAPI is not configured"));
    };
    let result = run(state, &config).await;
    let (status, message, report) = match &result {
        Ok(r) if r.held_removals.is_some() => (
            "held",
            Some("too many removals at once; waiting for an administrator".to_string()),
            r.clone(),
        ),
        Ok(r) => ("ok", None, r.clone()),
        Err(e) => ("failed", Some(e.to_string()), SyncReport::default()),
    };
    metrics::counter!("vpn10x_directory_sync_total", "status" => status).increment(1);
    if let Some(message) = &message {
        tracing::error!(status, message, "directory sync did not complete");
    }
    sqlx::query(
        r#"
        UPDATE directory_sync SET
          last_attempt_at = NOW(),
          last_success_at = CASE WHEN $1 = 'ok' THEN NOW() ELSE last_success_at END,
          status = $1, message = $2,
          members = CASE WHEN $1 = 'failed' THEN members ELSE $3 END,
          added = $4, disabled = $5,
          held_removals = CASE WHEN $1 = 'failed' THEN held_removals ELSE $6 END,
          approved_removals = CASE WHEN $1 = 'ok' THEN NULL ELSE approved_removals END
        "#,
    )
    .bind(status)
    .bind(&message)
    .bind(report.members as i32)
    .bind(report.added as i32)
    .bind(report.disabled as i32)
    .bind(report.held_removals.map(|n| n as i32))
    .execute(&state.db)
    .await?;
    result
}

async fn run(state: &AppState, config: &OpsApiConfig) -> AppResult<SyncReport> {
    let members = fetch_members(state, config).await?;
    let mut report = SyncReport {
        members: members.len(),
        ..Default::default()
    };
    let entitled: Vec<&Member> = members
        .iter()
        .filter(|m| {
            m.active
                && (config.allowed_roles.is_empty()
                    || m.roles.iter().any(|r| config.role_allowed(r)))
        })
        .collect();

    let uuids: Vec<&str> = entitled.iter().map(|m| m.uuid.as_str()).collect();
    let emails: Vec<&str> = entitled.iter().map(|m| m.email.as_str()).collect();
    let names: Vec<Option<&str>> = entitled.iter().map(|m| m.name.as_deref()).collect();

    // Link accounts that predate the directory. Never an administrator's: a
    // workspace manager can edit addresses in OpsAPI, and that must not be a
    // way to become one. Those are linked by signing in, or by hand.
    sqlx::query(
        r#"
        UPDATE users u SET external_id = m.uuid, updated_at = NOW()
        FROM UNNEST($1::text[], $2::text[]) AS m(uuid, email)
        WHERE lower(u.email) = m.email AND u.external_id IS NULL AND u.role <> 'admin'
          AND NOT EXISTS (SELECT 1 FROM users o WHERE o.external_id = m.uuid)
        "#,
    )
    .bind(&uuids)
    .bind(&emails)
    .execute(&state.db)
    .await?;

    // Follow changed addresses and names, where the address is free.
    sqlx::query(
        r#"
        UPDATE users u SET email = m.email, display_name = COALESCE(m.name, u.display_name),
               updated_at = NOW()
        FROM UNNEST($1::text[], $2::text[], $3::text[]) AS m(uuid, email, name)
        WHERE u.external_id = m.uuid
          AND (lower(u.email), u.display_name) IS DISTINCT FROM
              (m.email, COALESCE(m.name, u.display_name))
          AND NOT EXISTS (SELECT 1 FROM users o WHERE lower(o.email) = m.email AND o.id <> u.id)
        "#,
    )
    .bind(&uuids)
    .bind(&emails)
    .bind(&names)
    .execute(&state.db)
    .await?;

    let added: Vec<Uuid> = sqlx::query_scalar(
        r#"
        INSERT INTO users (email, display_name, external_id, active)
        SELECT m.email, m.name, m.uuid, TRUE
        FROM UNNEST($1::text[], $2::text[], $3::text[]) AS m(uuid, email, name)
        WHERE NOT EXISTS (SELECT 1 FROM users u
                          WHERE u.external_id = m.uuid OR lower(u.email) = m.email)
        ON CONFLICT DO NOTHING
        RETURNING id
        "#,
    )
    .bind(&uuids)
    .bind(&emails)
    .bind(&names)
    .fetch_all(&state.db)
    .await?;
    report.added = added.len();

    let known: HashSet<String> = sqlx::query_scalar::<_, String>(
        "SELECT external_id FROM users WHERE external_id = ANY($1)",
    )
    .bind(&uuids)
    .fetch_all(&state.db)
    .await?
    .into_iter()
    .collect();
    report.conflicts = uuids.iter().filter(|u| !known.contains(**u)).count();
    if report.conflicts > 0 {
        tracing::warn!(
            conflicts = report.conflicts,
            "some workspace members share an address with an account that is not linked to them"
        );
    }

    report.restored = sqlx::query(
        "UPDATE users SET active = TRUE, disabled_by = NULL, disabled_at = NULL, \
         updated_at = NOW() \
         WHERE external_id = ANY($1) AND NOT active AND disabled_by = 'directory'",
    )
    .bind(&uuids)
    .execute(&state.db)
    .await?
    .rows_affected() as usize;

    // Everyone OpsAPI vouched for once and no longer does.
    let current: i64 = sqlx::query_scalar(&format!(
        "SELECT COUNT(*) FROM users WHERE active AND external_id ~* '{UUID_PATTERN}'"
    ))
    .fetch_one(&state.db)
    .await?;
    let leaving: Vec<(Uuid, String)> = sqlx::query_as(&format!(
        "SELECT id, email FROM users WHERE active AND external_id ~* '{UUID_PATTERN}' \
         AND lower(external_id) <> ALL($1) ORDER BY email"
    ))
    .bind(&uuids)
    .fetch_all(&state.db)
    .await?;
    let approved: Option<i32> = sqlx::query_scalar("SELECT approved_removals FROM directory_sync")
        .fetch_one(&state.db)
        .await?;
    let limit = removal_limit(config, current as usize).max(approved.unwrap_or(0) as usize);
    if leaving.len() > limit {
        report.held_removals = Some(leaving.len());
    } else {
        for (id, email) in &leaving {
            let mut tx = state.db.begin().await?;
            let ended = users::disable(&mut tx, *id, DisabledBy::Directory).await?;
            audit::record_in(
                &mut tx,
                AuditEntry::new("user.disable")
                    .decision("allow")
                    .by_service(ACTOR)
                    .subject(*id)
                    .resource(email)
                    .details(serde_json::json!({
                        "reason": "no longer entitled in the OpsAPI workspace",
                        "sessions_ended": ended,
                    })),
            )
            .await?;
            tx.commit().await?;
        }
        report.disabled = leaving.len();
    }

    sync_role_groups(state, config, &entitled).await?;
    report.pending_applied = apply_pending(state, &uuids).await?;

    if report.added + report.restored > 0 {
        let mut conn = state.db.acquire().await?;
        audit::record_in(
            &mut conn,
            AuditEntry::new("directory.sync")
                .decision("allow")
                .by_service(ACTOR)
                .details(serde_json::json!(report)),
        )
        .await?;
    }
    Ok(report)
}

/// `external_id` also carries SCIM ids from other directories; only OpsAPI's
/// are uuids, and only those are this sync's to judge.
const UUID_PATTERN: &str = "^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$";

/// Make membership of role-mapped groups follow OpsAPI roles. A mapped group
/// belongs to the directory entirely; every other group is left alone.
async fn sync_role_groups(
    state: &AppState,
    config: &OpsApiConfig,
    members: &[&Member],
) -> AppResult<()> {
    let managed = config.sync.managed_groups();
    if managed.is_empty() {
        return Ok(());
    }
    for name in &managed {
        sqlx::query(
            "INSERT INTO groups (name, description) VALUES ($1, 'Managed by OpsAPI roles') \
             ON CONFLICT DO NOTHING",
        )
        .bind(name)
        .execute(&state.db)
        .await?;
    }
    let mapping: HashMap<String, &Vec<String>> = config
        .sync
        .role_groups
        .iter()
        .map(|(role, groups)| (role.to_ascii_lowercase(), groups))
        .collect();
    let (mut want_uuid, mut want_group) = (Vec::new(), Vec::new());
    for member in members {
        let groups: HashSet<&String> = member
            .roles
            .iter()
            .filter_map(|r| mapping.get(r))
            .flat_map(|g| g.iter())
            .collect();
        for group in groups {
            want_uuid.push(member.uuid.as_str());
            want_group.push(group.as_str());
        }
    }
    let mut tx = state.db.begin().await?;
    sqlx::query(
        r#"
        INSERT INTO group_memberships (group_id, user_id)
        SELECT g.id, u.id FROM UNNEST($1::text[], $2::text[]) AS w(uuid, group_name)
        JOIN users u ON u.external_id = w.uuid
        JOIN groups g ON g.name = w.group_name
        ON CONFLICT DO NOTHING
        "#,
    )
    .bind(&want_uuid)
    .bind(&want_group)
    .execute(&mut *tx)
    .await?;
    let removed = sqlx::query(
        r#"
        DELETE FROM group_memberships m USING users u, groups g
        WHERE m.user_id = u.id AND m.group_id = g.id AND g.name = ANY($3)
          AND NOT EXISTS (
            SELECT 1 FROM UNNEST($1::text[], $2::text[]) AS w(uuid, group_name)
            WHERE w.uuid = u.external_id AND w.group_name = g.name)
        "#,
    )
    .bind(&want_uuid)
    .bind(&want_group)
    .bind(&managed)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if removed > 0 {
        sessions::end_unentitled(&mut tx, None).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Give people who have now joined the access that was set up for them.
async fn apply_pending(state: &AppState, uuids: &[&str]) -> AppResult<usize> {
    let due: Vec<(Uuid, Uuid, String, Vec<String>, String)> = sqlx::query_as(
        r#"
        SELECT p.id, u.id, u.email, p.group_names, p.created_by
        FROM pending_access p JOIN users u ON lower(u.email) = lower(p.email)
        WHERE u.external_id = ANY($1) AND u.active AND p.expires_at > NOW()
        "#,
    )
    .bind(uuids)
    .fetch_all(&state.db)
    .await?;
    for (pending, user_id, email, groups, created_by) in &due {
        let mut tx = state.db.begin().await?;
        sqlx::query(
            "INSERT INTO group_memberships (group_id, user_id) \
             SELECT id, $1 FROM groups WHERE name = ANY($2) ON CONFLICT DO NOTHING",
        )
        .bind(user_id)
        .bind(groups)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM pending_access WHERE id = $1")
            .bind(pending)
            .execute(&mut *tx)
            .await?;
        audit::record_in(
            &mut tx,
            AuditEntry::new("access.granted")
                .decision("allow")
                .by_service(ACTOR)
                .subject(*user_id)
                .resource(email)
                .details(serde_json::json!({ "groups": groups, "requested_by": created_by })),
        )
        .await?;
        tx.commit().await?;
    }
    Ok(due.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_member_is_active_only_when_opsapi_says_so_outright() {
        let mut row = json!({
            "uuid": "0F8FAD5B-D9CB-469F-A165-70867728950E", "email": " Alice@Example.com ",
            "first_name": "Alice", "last_name": "", "active": true, "is_owner": true,
            "roles": [{ "role_name": "VPN-User" }],
        });
        let m = parse_member(&row).unwrap();
        assert_eq!(m.uuid, "0f8fad5b-d9cb-469f-a165-70867728950e");
        assert_eq!(m.email, "alice@example.com");
        assert_eq!(m.name.as_deref(), Some("Alice"));
        assert_eq!(m.roles, ["vpn-user", "owner"]);
        assert!(m.active);
        for not_yes in [json!(null), json!("true"), json!(false)] {
            row["active"] = not_yes;
            assert!(!parse_member(&row).unwrap().active);
        }
        row["uuid"] = json!("not-a-uuid");
        assert!(parse_member(&row).is_none());
    }
}

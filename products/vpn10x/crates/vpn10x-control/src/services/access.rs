//! Granting and taking away access.
//!
//! The one implementation behind the dashboard's buttons and the assistant's
//! confirmed actions, so the two cannot come to mean different things. Every
//! change here is made by a named administrator, commits together with its audit
//! record, and reaches the tunnels before it returns.

use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::services::audit::{self, AuditEntry};
use crate::services::{sessions, users};
use crate::state::AppState;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use uuid::Uuid;

/// People per bulk change. More than this is a directory change, and belongs in
/// the directory.
pub const MAX_BULK: usize = 500;

const PENDING_DAYS: i64 = 30;

/// An administrator, and which way they asked.
#[derive(Debug, Clone)]
pub struct Actor {
    pub user_id: Uuid,
    pub email: String,
    pub via: &'static str,
}

impl Actor {
    pub fn new(user: &AuthUser, via: &'static str) -> Self {
        Self {
            user_id: user.user_id,
            email: user.email.clone(),
            via,
        }
    }

    fn entry(&self, action: &str, details: serde_json::Value) -> AuditEntry {
        let mut details = details;
        details["via"] = self.via.into();
        AuditEntry::new(action)
            .decision("allow")
            .by_user(self.user_id, &self.email)
            .details(details)
    }
}

/// A change to someone's access. This is also what the assistant proposes: a
/// closed list, so there is nothing it can ask for that is not written here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    /// Give people access through groups, creating accounts as needed.
    Onboard {
        emails: Vec<String>,
        groups: Vec<String>,
    },
    /// Take all access away: account off, signed out, tunnels down.
    Offboard {
        emails: Vec<String>,
    },
    /// Undo an offboarding. Old sign-ins stay gone.
    Restore {
        emails: Vec<String>,
    },
    ChangeGroups {
        emails: Vec<String>,
        #[serde(default)]
        add: Vec<String>,
        #[serde(default)]
        remove: Vec<String>,
    },
    /// End live tunnels without changing access; people may reconnect.
    Disconnect {
        emails: Vec<String>,
    },
    RevokeDevice {
        device_id: Uuid,
    },
    RestoreDevice {
        device_id: Uuid,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub subject: String,
    pub ok: bool,
    pub message: String,
}

impl Outcome {
    fn ok(subject: &str, message: impl Into<String>) -> Self {
        Self {
            subject: subject.into(),
            ok: true,
            message: message.into(),
        }
    }
    fn no(subject: &str, message: impl Into<String>) -> Self {
        Self {
            subject: subject.into(),
            ok: false,
            message: message.into(),
        }
    }
}

struct Target {
    id: Uuid,
    active: bool,
    role: String,
}

impl Change {
    fn emails_mut(&mut self) -> Option<&mut Vec<String>> {
        match self {
            Change::Onboard { emails, .. }
            | Change::Offboard { emails }
            | Change::Restore { emails }
            | Change::ChangeGroups { emails, .. }
            | Change::Disconnect { emails } => Some(emails),
            Change::RevokeDevice { .. } | Change::RestoreDevice { .. } => None,
        }
    }

    /// Tidy and check a change without making it. Fails on anything that could
    /// never succeed, so a proposal shown to an administrator is a real one.
    pub async fn validate(&mut self, state: &AppState) -> AppResult<()> {
        if let Some(emails) = self.emails_mut() {
            for email in emails.iter_mut() {
                *email = email.trim().to_ascii_lowercase();
                if !valid_email(email) {
                    return Err(AppError::bad_request(format!(
                        "'{email}' is not an email address"
                    )));
                }
            }
            emails.sort();
            emails.dedup();
            if emails.is_empty() {
                return Err(AppError::bad_request("name at least one person"));
            }
            if emails.len() > MAX_BULK {
                return Err(AppError::bad_request(format!(
                    "at most {MAX_BULK} people at a time"
                )));
            }
        }
        match self {
            Change::Onboard { groups, .. } => {
                if groups.is_empty() {
                    return Err(AppError::bad_request(
                        "choose at least one group; without one, no policy lets them connect",
                    ));
                }
                check_groups(state, groups).await
            }
            Change::ChangeGroups { add, remove, .. } => {
                if add.is_empty() && remove.is_empty() {
                    return Err(AppError::bad_request("name a group to add or remove"));
                }
                check_groups(state, add).await?;
                check_groups(state, remove).await?;
                if add.iter().any(|g| remove.contains(g)) {
                    return Err(AppError::bad_request("a group is both added and removed"));
                }
                Ok(())
            }
            Change::RevokeDevice { device_id } | Change::RestoreDevice { device_id } => {
                let found: bool =
                    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM devices WHERE id = $1)")
                        .bind(*device_id)
                        .fetch_one(&state.db)
                        .await?;
                found.then_some(()).ok_or(AppError::NotFound)
            }
            _ => Ok(()),
        }
    }

    /// One sentence for a person deciding whether to allow this. Written from
    /// the change itself, never from anything the assistant says about it.
    pub async fn describe(&self, state: &AppState) -> AppResult<String> {
        let people = |emails: &[String]| match emails {
            [one] => one.clone(),
            many => format!("{} people", many.len()),
        };
        Ok(match self {
            Change::Onboard { emails, groups } => {
                format!(
                    "Give {} VPN access through {}",
                    people(emails),
                    groups.join(", ")
                )
            }
            Change::Offboard { emails } => format!(
                "Take away all VPN access from {} and end their tunnels now",
                people(emails)
            ),
            Change::Restore { emails } => format!("Restore VPN access for {}", people(emails)),
            Change::ChangeGroups {
                emails,
                add,
                remove,
            } => {
                let mut parts = Vec::new();
                if !add.is_empty() {
                    parts.push(format!("add to {}", add.join(", ")));
                }
                if !remove.is_empty() {
                    parts.push(format!("remove from {}", remove.join(", ")));
                }
                format!("Change groups for {}: {}", people(emails), parts.join("; "))
            }
            Change::Disconnect { emails } => format!(
                "End the live tunnels of {}; they may reconnect",
                people(emails)
            ),
            Change::RevokeDevice { device_id } | Change::RestoreDevice { device_id } => {
                let (name, email): (String, String) = sqlx::query_as(
                    "SELECT d.name, u.email FROM devices d JOIN users u ON u.id = d.user_id \
                     WHERE d.id = $1",
                )
                .bind(device_id)
                .fetch_optional(&state.db)
                .await?
                .ok_or(AppError::NotFound)?;
                if matches!(self, Change::RevokeDevice { .. }) {
                    format!(
                        "Revoke the device “{name}” belonging to {email} and end its tunnels now"
                    )
                } else {
                    format!("Let the revoked device “{name}” belonging to {email} connect again")
                }
            }
        })
    }

    /// Make the change. Each person is their own transaction: one failure is
    /// reported against that person and does not undo or stop the others.
    pub async fn apply(mut self, state: &AppState, actor: &Actor) -> AppResult<Vec<Outcome>> {
        self.validate(state).await?;
        let mut outcomes = Vec::new();
        match &self {
            Change::RevokeDevice { device_id } | Change::RestoreDevice { device_id } => {
                let revoke = matches!(self, Change::RevokeDevice { .. });
                outcomes.push(device(state, actor, *device_id, revoke).await?);
            }
            Change::Onboard { emails, .. }
            | Change::Offboard { emails }
            | Change::Restore { emails }
            | Change::ChangeGroups { emails, .. }
            | Change::Disconnect { emails } => {
                for email in emails {
                    outcomes.push(match self.apply_one(state, actor, email).await {
                        Ok(outcome) => outcome,
                        Err(e) => {
                            tracing::error!(error = %e, email, "access change failed");
                            Outcome::no(email, "failed; nothing was changed for this person")
                        }
                    });
                }
            }
        }
        Ok(outcomes)
    }

    async fn apply_one(&self, state: &AppState, actor: &Actor, email: &str) -> AppResult<Outcome> {
        let mut tx = state.db.begin().await?;
        // Locked, so this and a connect by the same person take turns.
        let target: Option<Target> = sqlx::query_as::<_, (Uuid, bool, String)>(
            "SELECT id, active, role FROM users WHERE lower(email) = $1 FOR UPDATE",
        )
        .bind(email)
        .fetch_optional(&mut *tx)
        .await?
        .map(|(id, active, role)| Target { id, active, role });

        let outcome = match (self, target) {
            (Change::Onboard { groups, .. }, target) => {
                onboard(&mut tx, state, actor, email, groups, target).await?
            }
            (Change::Offboard { .. }, None) => {
                let promised = sqlx::query("DELETE FROM pending_access WHERE lower(email) = $1")
                    .bind(email)
                    .execute(&mut *tx)
                    .await?
                    .rows_affected();
                if promised == 0 {
                    return Ok(Outcome::no(email, "no such person"));
                }
                audit::record_in(
                    &mut tx,
                    actor
                        .entry("access.pending_cancelled", serde_json::json!({}))
                        .resource(email),
                )
                .await?;
                Outcome::ok(
                    email,
                    "had not joined yet; their promised access is cancelled",
                )
            }
            (_, None) => return Ok(Outcome::no(email, "no such person")),

            (Change::Offboard { .. }, Some(t)) => {
                if t.id == actor.user_id {
                    return Ok(Outcome::no(email, "you cannot remove your own access"));
                }
                if t.role == "admin" {
                    return Ok(Outcome::no(
                        email,
                        "is an administrator; take the role away in the deployment's \
                         admin list first",
                    ));
                }
                let ended = users::disable(&mut tx, t.id, users::DisabledBy::Admin).await?;
                sqlx::query("DELETE FROM pending_access WHERE lower(email) = $1")
                    .bind(email)
                    .execute(&mut *tx)
                    .await?;
                audit::record_in(
                    &mut tx,
                    actor
                        .entry(
                            "user.disable",
                            serde_json::json!({ "sessions_ended": ended }),
                        )
                        .subject(t.id)
                        .resource(email),
                )
                .await?;
                Outcome::ok(email, format!("access removed; {} ended", tunnels(ended)))
            }
            (Change::Restore { .. }, Some(t)) => {
                if t.active {
                    return Ok(Outcome::ok(email, "already has an active account"));
                }
                users::enable(&mut tx, t.id).await?;
                audit::record_in(
                    &mut tx,
                    actor
                        .entry("user.enable", serde_json::json!({}))
                        .subject(t.id)
                        .resource(email),
                )
                .await?;
                Outcome::ok(email, "restored; they need to sign in again")
            }
            (Change::ChangeGroups { add, remove, .. }, Some(t)) => {
                join(&mut tx, t.id, add).await?;
                sqlx::query(
                    "DELETE FROM group_memberships m USING groups g \
                     WHERE g.id = m.group_id AND m.user_id = $1 AND g.name = ANY($2)",
                )
                .bind(t.id)
                .bind(remove)
                .execute(&mut *tx)
                .await?;
                let ended = sessions::end_unentitled(&mut tx, Some(t.id)).await?;
                audit::record_in(
                    &mut tx,
                    actor
                        .entry(
                            "access.groups_changed",
                            serde_json::json!({
                                "added": add, "removed": remove, "sessions_ended": ended,
                            }),
                        )
                        .subject(t.id)
                        .resource(email),
                )
                .await?;
                Outcome::ok(email, format!("groups updated; {} ended", tunnels(ended)))
            }
            (Change::Disconnect { .. }, Some(t)) => {
                let ended = sessions::end_user_sessions(&mut tx, t.id).await?;
                audit::record_in(
                    &mut tx,
                    actor
                        .entry(
                            "session.revoke",
                            serde_json::json!({ "sessions_ended": ended }),
                        )
                        .subject(t.id)
                        .resource(email),
                )
                .await?;
                Outcome::ok(email, format!("{} ended", tunnels(ended)))
            }
            (Change::RevokeDevice { .. } | Change::RestoreDevice { .. }, Some(_)) => {
                unreachable!("device changes name a device, not a person")
            }
        };
        tx.commit().await?;
        Ok(outcome)
    }
}

async fn onboard(
    tx: &mut PgConnection,
    state: &AppState,
    actor: &Actor,
    email: &str,
    groups: &[String],
    target: Option<Target>,
) -> AppResult<Outcome> {
    if let Some(t) = target {
        if !t.active {
            return Ok(Outcome::no(
                email,
                "was offboarded; restore them if that is what you mean",
            ));
        }
        join(tx, t.id, groups).await?;
        audit::record_in(
            tx,
            actor
                .entry("access.granted", serde_json::json!({ "groups": groups }))
                .subject(t.id)
                .resource(email),
        )
        .await?;
        return Ok(Outcome::ok(email, format!("now in {}", groups.join(", "))));
    }

    // With OpsAPI, who exists is OpsAPI's to say: an account made up here would
    // not be the person's OpsAPI account. Remember the access until they join.
    if state.config.identity.opsapi.is_some() {
        sqlx::query(
            r#"
            INSERT INTO pending_access (email, group_names, created_by, expires_at)
            VALUES ($1, $2, $3, $4)
            ON CONFLICT (lower(email)) DO UPDATE SET
              group_names = EXCLUDED.group_names, created_by = EXCLUDED.created_by,
              expires_at = EXCLUDED.expires_at
            "#,
        )
        .bind(email)
        .bind(groups)
        .bind(&actor.email)
        .bind(Utc::now() + Duration::days(PENDING_DAYS))
        .execute(&mut *tx)
        .await?;
        audit::record_in(
            tx,
            actor
                .entry("access.pending", serde_json::json!({ "groups": groups }))
                .resource(email),
        )
        .await?;
        return Ok(Outcome::ok(
            email,
            format!(
                "not in the OpsAPI workspace yet. Invite them there; access starts by itself \
                 when they join (within {PENDING_DAYS} days)"
            ),
        ));
    }

    let id: Uuid = sqlx::query_scalar("INSERT INTO users (email) VALUES ($1) RETURNING id")
        .bind(email)
        .fetch_one(&mut *tx)
        .await?;
    join(tx, id, groups).await?;
    audit::record_in(
        tx,
        actor
            .entry(
                "access.granted",
                serde_json::json!({ "groups": groups, "created": true }),
            )
            .subject(id)
            .resource(email),
    )
    .await?;
    Ok(Outcome::ok(
        email,
        format!(
            "account created, in {}; they can sign in now",
            groups.join(", ")
        ),
    ))
}

fn tunnels(n: u64) -> String {
    match n {
        1 => "1 tunnel".into(),
        n => format!("{n} tunnels"),
    }
}

async fn join(tx: &mut PgConnection, user_id: Uuid, groups: &[String]) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO group_memberships (group_id, user_id) \
         SELECT id, $1 FROM groups WHERE name = ANY($2) ON CONFLICT DO NOTHING",
    )
    .bind(user_id)
    .bind(groups)
    .execute(tx)
    .await?;
    Ok(())
}

async fn device(state: &AppState, actor: &Actor, id: Uuid, revoke: bool) -> AppResult<Outcome> {
    let mut tx = state.db.begin().await?;
    let (name, owner): (String, Uuid) = sqlx::query_as(
        "UPDATE devices SET revoked = $2, revoked_at = CASE WHEN $2 THEN NOW() END, \
         updated_at = NOW() WHERE id = $1 RETURNING name, user_id",
    )
    .bind(id)
    .bind(revoke)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;
    let ended = if revoke {
        sessions::end_device_sessions(&mut tx, id).await?
    } else {
        0
    };
    let action = if revoke {
        "device.revoke"
    } else {
        "device.restore"
    };
    audit::record_in(
        &mut tx,
        actor
            .entry(action, serde_json::json!({ "sessions_ended": ended }))
            .subject(owner)
            .device(id)
            .resource(&name),
    )
    .await?;
    tx.commit().await?;
    Ok(Outcome::ok(
        &name,
        if revoke {
            format!("device revoked; {} ended", tunnels(ended))
        } else {
            "device may connect again".into()
        },
    ))
}

fn valid_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && email.len() <= 254
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && email
            .chars()
            .all(|c| c.is_ascii_graphic() && !matches!(c, '<' | '>' | '"' | ',' | ';' | '\\'))
        && !domain.contains('@')
}

/// Every group exists, and none belongs to the directory — a change to one of
/// those would be undone by the next sync.
async fn check_groups(state: &AppState, groups: &mut Vec<String>) -> AppResult<()> {
    groups.sort();
    groups.dedup();
    let known: Vec<String> = sqlx::query_scalar("SELECT name FROM groups WHERE name = ANY($1)")
        .bind(&*groups)
        .fetch_all(&state.db)
        .await?;
    if let Some(missing) = groups.iter().find(|g| !known.contains(g)) {
        return Err(AppError::bad_request(format!(
            "there is no group called '{missing}'"
        )));
    }
    if let Some(opsapi) = state.config.identity.opsapi.as_ref() {
        if opsapi.sync.enabled {
            let managed = opsapi.sync.managed_groups();
            if let Some(group) = groups.iter().find(|g| managed.contains(g)) {
                return Err(AppError::bad_request(format!(
                    "'{group}' follows OpsAPI roles; change the person's role in OpsAPI instead"
                )));
            }
        }
    }
    Ok(())
}

// Reading ------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PeopleQuery {
    /// Part of a name or email address.
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub group: Option<String>,
    /// `active`, `disabled` or `connected`.
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub offset: Option<i64>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Person {
    pub id: Uuid,
    pub email: String,
    pub display_name: Option<String>,
    pub role: String,
    pub active: bool,
    pub disabled_by: Option<String>,
    pub from_directory: bool,
    pub groups: Vec<String>,
    pub devices: i64,
    pub live_tunnels: i64,
    pub last_connected_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize)]
pub struct People {
    pub items: Vec<Person>,
    pub total: i64,
}

pub async fn people(state: &AppState, q: &PeopleQuery) -> AppResult<People> {
    // A search for `%` means the character, not "everything".
    let pattern = q
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            let escaped = s
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            format!("%{escaped}%")
        });
    if let Some(status) = q.status.as_deref() {
        if !matches!(status, "active" | "disabled" | "connected") {
            return Err(AppError::bad_request(
                "status must be active, disabled or connected",
            ));
        }
    }
    const FILTER: &str = r#"
        FROM users u
        WHERE ($1::text IS NULL OR u.email ILIKE $1 OR u.display_name ILIKE $1)
          AND ($2::text IS NULL OR EXISTS (
                SELECT 1 FROM group_memberships m JOIN groups g ON g.id = m.group_id
                WHERE m.user_id = u.id AND g.name = $2))
          AND ($3::text IS NULL
               OR ($3 = 'active' AND u.active)
               OR ($3 = 'disabled' AND NOT u.active)
               OR ($3 = 'connected' AND EXISTS (
                     SELECT 1 FROM sessions s WHERE s.user_id = u.id AND s.status = 'active')))
    "#;
    let total: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) {FILTER}"))
        .bind(&pattern)
        .bind(&q.group)
        .bind(&q.status)
        .fetch_one(&state.db)
        .await?;
    let items = sqlx::query_as::<_, Person>(&format!(
        r#"
        SELECT u.id, u.email, u.display_name, u.role, u.active, u.disabled_by,
               u.external_id IS NOT NULL AS from_directory,
               COALESCE((SELECT array_agg(g.name ORDER BY g.name) FROM group_memberships m
                         JOIN groups g ON g.id = m.group_id WHERE m.user_id = u.id), '{{}}') AS groups,
               (SELECT COUNT(*) FROM devices d WHERE d.user_id = u.id AND NOT d.revoked) AS devices,
               (SELECT COUNT(*) FROM sessions s
                WHERE s.user_id = u.id AND s.status = 'active') AS live_tunnels,
               (SELECT MAX(s.created_at) FROM sessions s WHERE s.user_id = u.id) AS last_connected_at
        FROM (SELECT u.* {FILTER} ORDER BY lower(u.email) LIMIT $4 OFFSET $5) u
        ORDER BY lower(u.email)
        "#
    ))
    .bind(&pattern)
    .bind(&q.group)
    .bind(&q.status)
    .bind(q.limit.unwrap_or(50).clamp(1, 200))
    .bind(q.offset.unwrap_or(0).max(0))
    .fetch_all(&state.db)
    .await?;
    Ok(People { items, total })
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct DeviceRow {
    pub id: Uuid,
    pub name: String,
    pub platform: String,
    pub os_version: Option<String>,
    pub revoked: bool,
    pub registered_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct TunnelRow {
    pub id: Uuid,
    pub device_id: Uuid,
    pub network: String,
    pub gateway: String,
    pub address: String,
    pub started_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Event {
    pub action: String,
    pub decision: Option<String>,
    pub actor: Option<String>,
    pub resource: Option<String>,
    pub details: serde_json::Value,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct PersonDetail {
    #[serde(flatten)]
    pub person: Person,
    pub device_list: Vec<DeviceRow>,
    pub tunnels: Vec<TunnelRow>,
    /// Networks their groups entitle them to, posture aside.
    pub networks: Vec<String>,
    pub recent: Vec<Event>,
}

pub async fn person(state: &AppState, email: &str) -> AppResult<PersonDetail> {
    let email = email.trim().to_ascii_lowercase();
    let found = people(
        state,
        &PeopleQuery {
            search: Some(email.clone()),
            limit: Some(200),
            ..Default::default()
        },
    )
    .await?;
    let person = found
        .items
        .into_iter()
        .find(|p| p.email.eq_ignore_ascii_case(&email))
        .ok_or(AppError::NotFound)?;
    let device_list = sqlx::query_as(
        "SELECT id, name, platform, os_version, revoked, created_at AS registered_at \
         FROM devices WHERE user_id = $1 ORDER BY created_at DESC LIMIT 100",
    )
    .bind(person.id)
    .fetch_all(&state.db)
    .await?;
    let tunnels = sqlx::query_as(
        "SELECT s.id, s.device_id, n.name AS network, g.name AS gateway, \
         host(s.assigned_ip) AS address, s.created_at AS started_at, s.expires_at \
         FROM sessions s JOIN networks n ON n.id = s.network_id JOIN gateways g ON g.id = s.gateway_id \
         WHERE s.user_id = $1 AND s.status = 'active' ORDER BY s.created_at DESC",
    )
    .bind(person.id)
    .fetch_all(&state.db)
    .await?;
    let policies = sessions::load_active_policies(&state.db).await?;
    let all: Vec<String> = sqlx::query_scalar("SELECT name FROM networks ORDER BY name")
        .fetch_all(&state.db)
        .await?;
    let networks = all
        .into_iter()
        .filter(|n| {
            person.active && vpn10x_policy::entitled(&policies, &person.email, &person.groups, n)
        })
        .collect();
    let recent = events(state, Some(person.id), None, None, 20).await?;
    Ok(PersonDetail {
        person,
        device_list,
        tunnels,
        networks,
        recent,
    })
}

pub async fn events(
    state: &AppState,
    user_id: Option<Uuid>,
    action: Option<&str>,
    decision: Option<&str>,
    limit: i64,
) -> AppResult<Vec<Event>> {
    Ok(sqlx::query_as(
        "SELECT action, decision, actor_id AS actor, resource, details, created_at AS at \
         FROM audit_events WHERE ($1::uuid IS NULL OR user_id = $1) \
         AND ($2::text IS NULL OR action = $2) AND ($3::text IS NULL OR decision = $3) \
         ORDER BY seq DESC LIMIT $4",
    )
    .bind(user_id)
    .bind(action)
    .bind(decision)
    .bind(limit.clamp(1, 200))
    .fetch_all(&state.db)
    .await?)
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct GatewayRow {
    pub id: Uuid,
    pub name: String,
    pub network: Option<String>,
    pub endpoint: String,
    pub online: bool,
    pub draining: bool,
    pub live_tunnels: i64,
    pub capacity: i32,
    pub address_pool: Option<String>,
    /// Applied the newest configuration — so every revocation has landed.
    pub up_to_date: bool,
    pub last_heartbeat_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct NetworkRow {
    pub id: Uuid,
    pub name: String,
    pub cidr: String,
    pub addresses_used: i64,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct GroupRow {
    pub name: String,
    pub description: Option<String>,
    pub members: i64,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct SyncRow {
    pub status: String,
    pub message: Option<String>,
    pub last_attempt_at: Option<DateTime<Utc>>,
    pub last_success_at: Option<DateTime<Utc>>,
    pub members: i32,
    pub held_removals: Option<i32>,
}

#[derive(Debug, Serialize)]
pub struct Overview {
    pub people: i64,
    pub disabled: i64,
    pub devices: i64,
    pub live_tunnels: i64,
    pub refused_today: i64,
    pub pending: Vec<String>,
    pub gateways: Vec<GatewayRow>,
    pub networks: Vec<NetworkRow>,
    pub groups: Vec<GroupRow>,
    /// Absent when directory sync is not switched on.
    pub directory: Option<SyncRow>,
}

pub async fn overview(state: &AppState) -> AppResult<Overview> {
    let (people, disabled, devices, live_tunnels, refused_today): (i64, i64, i64, i64, i64) =
        sqlx::query_as(
            r#"
            SELECT (SELECT COUNT(*) FROM users WHERE active),
                   (SELECT COUNT(*) FROM users WHERE NOT active),
                   (SELECT COUNT(*) FROM devices WHERE NOT revoked),
                   (SELECT COUNT(*) FROM sessions WHERE status = 'active'),
                   (SELECT COUNT(*) FROM audit_events WHERE action = 'session.create'
                    AND decision = 'deny' AND created_at > NOW() - INTERVAL '24 hours')
            "#,
        )
        .fetch_one(&state.db)
        .await?;
    let pending = sqlx::query_scalar("SELECT email FROM pending_access ORDER BY email LIMIT 200")
        .fetch_all(&state.db)
        .await?;
    let gateways = sqlx::query_as(
        r#"
        SELECT g.id, g.name, n.name AS network, g.endpoint, g.draining, g.capacity,
               g.address_pool::text AS address_pool, g.last_heartbeat_at,
               COALESCE(g.healthy AND g.last_heartbeat_at > NOW() - make_interval(secs => $1),
                        FALSE) AS online,
               g.applied_version = g.config_version AS up_to_date,
               (SELECT COUNT(*) FROM wireguard_peers p WHERE p.gateway_id = g.id) AS live_tunnels
        FROM gateways g LEFT JOIN networks n ON n.id = g.network_id ORDER BY g.name
        "#,
    )
    .bind(sessions::GATEWAY_STALE_SECS as f64)
    .fetch_all(&state.db)
    .await?;
    let networks = sqlx::query_as(
        "SELECT n.id, n.name, n.cidr::text AS cidr, (SELECT COUNT(*) FROM ipam_allocations a \
         WHERE a.network_id = n.id) AS addresses_used FROM networks n ORDER BY n.name",
    )
    .fetch_all(&state.db)
    .await?;
    let groups = sqlx::query_as(
        "SELECT g.name, g.description, (SELECT COUNT(*) FROM group_memberships m \
         WHERE m.group_id = g.id) AS members FROM groups g ORDER BY g.name",
    )
    .fetch_all(&state.db)
    .await?;
    let syncing = state
        .config
        .identity
        .opsapi
        .as_ref()
        .is_some_and(|o| o.sync.enabled);
    let directory = if syncing {
        sqlx::query_as(
            "SELECT status, message, last_attempt_at, last_success_at, members, held_removals \
             FROM directory_sync",
        )
        .fetch_optional(&state.db)
        .await?
    } else {
        None
    };
    Ok(Overview {
        people,
        disabled,
        devices,
        live_tunnels,
        refused_today,
        pending,
        gateways,
        networks,
        groups,
        directory,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_checked_before_anything_is_stored() {
        for good in ["a@b.co", "first.last+tag@sub.example.com"] {
            assert!(valid_email(good), "{good}");
        }
        for bad in [
            "",
            "a",
            "@b.co",
            "a@",
            "a@b",
            "a@b.co, c@d.co",
            "a b@c.co",
            "a@b@c.co",
            "<a@b.co>",
        ] {
            assert!(!valid_email(bad), "{bad}");
        }
    }
}

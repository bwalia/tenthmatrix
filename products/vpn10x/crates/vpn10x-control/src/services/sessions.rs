use crate::error::{AppError, AppResult};
use crate::services::audit::{self, AuditEntry};
use crate::services::groups::GroupService;
use crate::services::ipam;
use crate::services::networks::NetworkService;
use crate::state::AppState;
use chrono::{DateTime, Duration, Utc};
use ipnetwork::IpNetwork;
use sqlx::PgConnection;
use std::net::IpAddr;
use uuid::Uuid;
use vpn10x_policy::{
    device_reports_managed, entitled, evaluate, AccessPolicyDocument, EvaluationInput,
};
use vpn10x_types::{
    ClientWireGuardConfig, CreateSessionRequest, CreateSessionResponse, Session, SessionIdentity,
    SessionStatus,
};

pub struct SessionService {
    state: AppState,
}

impl SessionService {
    pub fn new(state: AppState) -> Self {
        Self { state }
    }

    pub async fn list(&self) -> AppResult<Vec<Session>> {
        let rows = self.fetch_sessions(None).await?;
        Ok(rows)
    }

    /// Sessions belonging to one user, for a member reading their own.
    pub async fn list_for_user(&self, user_id: Uuid) -> AppResult<Vec<Session>> {
        self.fetch_sessions(Some(user_id)).await
    }

    /// Who owns a session, for ownership checks before revocation.
    pub async fn owner_of(&self, session_id: Uuid) -> AppResult<Option<Uuid>> {
        Ok(
            sqlx::query_scalar("SELECT user_id FROM sessions WHERE id = $1")
                .bind(session_id)
                .fetch_optional(&self.state.db)
                .await?,
        )
    }

    /// Authorise and create a session, atomically.
    ///
    /// Everything that decides access is read under a lock that the matching
    /// revocation also takes — the user row for "disabled" and group changes,
    /// the device row for "revoked" — so a revocation either sees this session
    /// and ends it, or is seen by this request and refuses it. There is no
    /// window in which someone who has just been cut off ends up with a tunnel.
    pub async fn create(
        &self,
        user_id: Uuid,
        user_email: &str,
        req: CreateSessionRequest,
    ) -> AppResult<CreateSessionResponse> {
        let network = NetworkService::new(self.state.clone())
            .get(req.network_id)
            .await?
            .ok_or(AppError::NotFound)?;
        let routes = NetworkService::new(self.state.clone())
            .routes_for(req.network_id)
            .await?;
        let policies = load_active_policies(&self.state.db).await?;

        let mut tx = self.state.db.begin().await?;

        let active: Option<bool> =
            sqlx::query_scalar("SELECT active FROM users WHERE id = $1 FOR SHARE")
                .bind(user_id)
                .fetch_optional(&mut *tx)
                .await?;
        if active != Some(true) {
            return Err(AppError::Unauthorized);
        }
        let device: Option<(String, bool)> = sqlx::query_as(
            "SELECT wireguard_public_key, revoked FROM devices \
             WHERE id = $1 AND user_id = $2 FOR UPDATE",
        )
        .bind(req.device_id)
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((wg_pub, revoked)) = device else {
            return Err(AppError::NotFound);
        };
        if revoked {
            return Err(AppError::Forbidden);
        }

        let groups: Vec<String> = sqlx::query_scalar(
            "SELECT g.name FROM groups g JOIN group_memberships m ON m.group_id = g.id \
             WHERE m.user_id = $1",
        )
        .bind(user_id)
        .fetch_all(&mut *tx)
        .await?;
        let mut decision = evaluate(
            &policies,
            &EvaluationInput {
                user_email,
                groups: &groups,
                resource: &network.name,
                posture: &req.posture,
                // Was hardcoded true, which made `device.managed` in a policy
                // satisfied by every device that asked. It is the endpoint's
                // own report now - weaker than a record the administrator
                // keeps, and the direction to take this next, but no longer a
                // requirement that cannot fail.
                device_managed: device_reports_managed(&req.posture),
            },
        );
        if let Some(name) = decision.policy_name.clone() {
            if let Some((pid, ver, commit)) = policy_meta(&mut tx, &name).await? {
                decision.policy_id = Some(pid);
                decision.policy_version = Some(ver);
                decision.git_commit = commit;
            }
        }

        metrics::counter!("vpn10x_policy_decisions").increment(1);
        let mut entry = AuditEntry::new("session.create")
            .by_user(user_id, user_email)
            .device(req.device_id)
            .resource(&network.name)
            .git_commit(decision.git_commit.as_deref());
        if let (Some(id), Some(version)) = (decision.policy_id, decision.policy_version) {
            entry = entry.policy(id, version);
        }
        if !decision.allow {
            metrics::counter!("vpn10x_policy_denials").increment(1);
            let entry = entry
                .decision("deny")
                .details(serde_json::json!({ "reason": decision.reason }));
            audit::record_in(&mut tx, entry).await?;
            tx.commit().await?;
            return Err(AppError::Forbidden);
        }

        // A device has one tunnel per network. Reconnecting replaces it, which
        // is also how a client moves off a gateway that has gone away.
        let previous: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM sessions WHERE device_id = $1 AND network_id = $2 AND status = 'active'",
        )
        .bind(req.device_id)
        .bind(req.network_id)
        .fetch_all(&mut *tx)
        .await?;
        let mut touched = end_without_telling(&mut tx, &previous, "revoked").await?;

        let gateway = pick_gateway(&mut tx, req.network_id, req.avoid_gateway.as_deref()).await?;
        let duration_secs = decision.session_duration_secs.unwrap_or(8 * 3600);
        let expires_at = Utc::now() + Duration::seconds(duration_secs);
        let session_id = Uuid::new_v4();
        let assigned_ip =
            ipam::allocate(&mut tx, req.network_id, session_id, gateway.address_pool).await;
        // The allocation row references the session, so the constraint is
        // deferred to commit (migration 007) and the address can come first.
        let assigned_ip = assigned_ip?;

        sqlx::query(
            r#"
            INSERT INTO sessions
              (id, user_id, device_id, gateway_id, network_id, policy_id, policy_version,
               assigned_ip, status, expires_at)
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8,'active',$9)
            "#,
        )
        .bind(session_id)
        .bind(user_id)
        .bind(req.device_id)
        .bind(gateway.id)
        .bind(req.network_id)
        .bind(decision.policy_id)
        .bind(decision.policy_version)
        .bind(assigned_ip)
        .bind(expires_at)
        .execute(&mut *tx)
        .await?;

        // On the gateway a peer may use only its own address, whatever routes
        // the client is given.
        sqlx::query(
            r#"
            INSERT INTO wireguard_peers
              (session_id, gateway_id, device_id, public_key, allowed_ips, expires_at)
            VALUES ($1,$2,$3,$4,$5,$6)
            "#,
        )
        .bind(session_id)
        .bind(gateway.id)
        .bind(req.device_id)
        .bind(&wg_pub)
        .bind(vec![assigned_ip])
        .bind(expires_at)
        .execute(&mut *tx)
        .await?;

        // Last, because both of these serialise with other connects: the
        // gateway's row, and the audit chain's lock.
        touched.push(gateway.id);
        bump_gateways(&mut tx, &touched).await?;
        audit::record_in(
            &mut tx,
            entry.decision("allow").details(serde_json::json!({
                "session_id": session_id,
                "gateway": gateway.name,
                "assigned_ip": assigned_ip.to_string(),
                "expires_at": expires_at,
            })),
        )
        .await?;
        tx.commit().await?;

        let client_allowed = if routes.is_empty() {
            vec![network.cidr.clone()]
        } else {
            routes
        };
        let session = Session {
            id: session_id,
            user_id,
            device_id: req.device_id,
            gateway_id: gateway.id,
            network_id: req.network_id,
            policy_id: decision.policy_id,
            policy_version: decision.policy_version,
            assigned_ip: assigned_ip.to_string(),
            status: SessionStatus::Active,
            created_at: Utc::now(),
            expires_at,
        };
        Ok(CreateSessionResponse {
            session,
            decision,
            wireguard: ClientWireGuardConfig {
                interface_address: assigned_ip.to_string(),
                dns: network.dns_servers,
                peer_public_key: gateway.public_key,
                peer_endpoint: gateway.endpoint,
                allowed_ips: client_allowed,
                persistent_keepalive: 25,
            },
        })
    }

    /// Resolve an overlay address to the identity behind it.
    ///
    /// Used by edge proxies to enforce per-user access on VPN-only endpoints.
    /// Only active, unexpired sessions resolve: a revoked or expired session is
    /// indistinguishable from an unknown address, so the caller denies either
    /// way without needing to interpret status itself.
    ///
    /// The address is matched exactly against the allocation, so one client
    /// cannot borrow another's identity by claiming a neighbouring address.
    pub async fn identity_by_ip(&self, ip: IpAddr) -> AppResult<Option<SessionIdentity>> {
        let host = IpNetwork::new(ip, if ip.is_ipv4() { 32 } else { 128 })
            .map_err(|e| AppError::bad_request(e.to_string()))?;

        let row: Option<(Uuid, Uuid, String, Uuid, IpNetwork, DateTime<Utc>)> = sqlx::query_as(
            r#"
            SELECT s.id, s.user_id, u.email, s.device_id, s.assigned_ip, s.expires_at
            FROM sessions s
            JOIN users u ON u.id = s.user_id
            WHERE s.assigned_ip = $1
              AND s.status = 'active'
              AND s.expires_at > NOW()
              AND u.active = TRUE
            ORDER BY s.created_at DESC
            LIMIT 1
            "#,
        )
        .bind(host)
        .fetch_optional(&self.state.db)
        .await?;

        let Some((session_id, user_id, email, device_id, assigned_ip, expires_at)) = row else {
            return Ok(None);
        };

        let groups = GroupService::new(self.state.clone())
            .user_group_names(user_id)
            .await?;

        Ok(Some(SessionIdentity {
            session_id,
            user_id,
            email,
            device_id,
            groups,
            assigned_ip: assigned_ip.to_string(),
            expires_at,
        }))
    }

    pub async fn revoke(&self, session_id: Uuid) -> AppResult<bool> {
        let mut tx = self.state.db.begin().await?;
        let ended = end_sessions(&mut tx, &[session_id], "revoked").await?;
        tx.commit().await?;
        Ok(ended > 0)
    }

    async fn fetch_sessions(&self, user_id: Option<Uuid>) -> AppResult<Vec<Session>> {
        let rows: Vec<(
            Uuid,
            Uuid,
            Uuid,
            Uuid,
            Uuid,
            Option<Uuid>,
            Option<i64>,
            ipnetwork::IpNetwork,
            String,
            DateTime<Utc>,
            DateTime<Utc>,
        )> = if let Some(uid) = user_id {
            sqlx::query_as(
                r#"
                SELECT id, user_id, device_id, gateway_id, network_id, policy_id, policy_version,
                       assigned_ip, status, created_at, expires_at
                FROM sessions WHERE user_id = $1 ORDER BY created_at DESC
                "#,
            )
            .bind(uid)
            .fetch_all(&self.state.db)
            .await?
        } else {
            sqlx::query_as(
                r#"
                SELECT id, user_id, device_id, gateway_id, network_id, policy_id, policy_version,
                       assigned_ip, status, created_at, expires_at
                FROM sessions ORDER BY created_at DESC LIMIT 200
                "#,
            )
            .fetch_all(&self.state.db)
            .await?
        };

        Ok(rows
            .into_iter()
            .map(|r| Session {
                id: r.0,
                user_id: r.1,
                device_id: r.2,
                gateway_id: r.3,
                network_id: r.4,
                policy_id: r.5,
                policy_version: r.6,
                assigned_ip: r.7.to_string(),
                status: match r.8.as_str() {
                    "expired" => SessionStatus::Expired,
                    "revoked" => SessionStatus::Revoked,
                    _ => SessionStatus::Active,
                },
                created_at: r.9,
                expires_at: r.10,
            })
            .collect())
    }
}

/// End sessions and take their tunnels down: status, peer, address and the
/// gateway's configuration version all change in the caller's transaction, so
/// none can be left behind. Returns how many were still active.
pub async fn end_sessions(tx: &mut PgConnection, ids: &[Uuid], status: &str) -> AppResult<u64> {
    let gateways = end_without_telling(tx, ids, status).await?;
    bump_gateways(tx, &gateways).await?;
    Ok(gateways.len() as u64)
}

/// The same, leaving the caller to bump the gateways returned, one entry per
/// session. For a caller with a gateway of its own to bump: taking those locks
/// in two goes is how two devices swapping gateways would deadlock.
async fn end_without_telling(
    tx: &mut PgConnection,
    ids: &[Uuid],
    status: &str,
) -> AppResult<Vec<Uuid>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    // Locked in id order, for the same reason: bulk revocations may overlap.
    let ended: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "WITH due AS (SELECT id FROM sessions WHERE id = ANY($1) AND status = 'active' \
                      ORDER BY id FOR UPDATE) \
         UPDATE sessions s SET status = $2 FROM due WHERE s.id = due.id \
         RETURNING s.id, s.gateway_id",
    )
    .bind(ids)
    .bind(status)
    .fetch_all(&mut *tx)
    .await?;
    let ended_ids: Vec<Uuid> = ended.iter().map(|e| e.0).collect();
    sqlx::query("DELETE FROM wireguard_peers WHERE session_id = ANY($1)")
        .bind(&ended_ids)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM ipam_allocations WHERE session_id = ANY($1)")
        .bind(&ended_ids)
        .execute(&mut *tx)
        .await?;
    Ok(ended.into_iter().map(|e| e.1).collect())
}

pub async fn end_user_sessions(tx: &mut PgConnection, user_id: Uuid) -> AppResult<u64> {
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM sessions WHERE user_id = $1 AND status = 'active'")
            .bind(user_id)
            .fetch_all(&mut *tx)
            .await?;
    end_sessions(tx, &ids, "revoked").await
}

pub async fn end_device_sessions(tx: &mut PgConnection, device_id: Uuid) -> AppResult<u64> {
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM sessions WHERE device_id = $1 AND status = 'active'")
            .bind(device_id)
            .fetch_all(&mut *tx)
            .await?;
    end_sessions(tx, &ids, "revoked").await
}

/// Tell gateways their configuration changed. Locked in id order, so two
/// revocations spanning the same gateways cannot deadlock.
async fn bump_gateways(tx: &mut PgConnection, ids: &[Uuid]) -> AppResult<()> {
    // NO KEY: inserting a session locks its gateway's key through the foreign
    // key. A plain FOR UPDATE conflicts with that, so two people connecting to
    // the same gateway would each wait for the other.
    sqlx::query(
        "WITH locked AS (SELECT id FROM gateways WHERE id = ANY($1) ORDER BY id FOR NO KEY UPDATE) \
         UPDATE gateways g SET config_version = config_version + 1, updated_at = NOW() \
         FROM locked WHERE g.id = locked.id",
    )
    .bind(ids)
    .execute(tx)
    .await?;
    Ok(())
}

/// End sessions their owners' groups no longer entitle them to.
///
/// Policy is evaluated on connect; a group or policy change afterwards would
/// otherwise take effect only when the session ran out, hours later. Posture
/// is not re-judged here — it is only reported on connect.
///
/// `user_id` limits the check to one person, inside the transaction that
/// changed them; `None` checks everyone, for policy changes.
pub async fn end_unentitled(tx: &mut PgConnection, user_id: Option<Uuid>) -> AppResult<u64> {
    let policies = load_active_policies(&mut *tx).await?;
    let rows: Vec<(Uuid, String, String, Vec<String>)> = sqlx::query_as(
        r#"
        SELECT s.id, u.email, n.name,
               COALESCE((SELECT array_agg(g.name) FROM group_memberships m
                         JOIN groups g ON g.id = m.group_id WHERE m.user_id = u.id), '{}')
        FROM sessions s
        JOIN users u ON u.id = s.user_id
        JOIN networks n ON n.id = s.network_id
        WHERE s.status = 'active' AND ($1::uuid IS NULL OR s.user_id = $1)
        "#,
    )
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await?;
    let gone: Vec<Uuid> = rows
        .into_iter()
        .filter(|(_, email, network, groups)| !entitled(&policies, email, groups, network))
        .map(|r| r.0)
        .collect();
    let ended = end_sessions(tx, &gone, "revoked").await?;
    // A change to one person is recorded by whoever made it. Here nobody was
    // named, so without this their tunnels would end unexplained.
    if user_id.is_none() && ended > 0 {
        audit::record_in(
            tx,
            AuditEntry::new("session.revoke").details(serde_json::json!({
                "reason": "no longer allowed by policy",
                "sessions_ended": ended,
            })),
        )
        .await?;
    }
    Ok(ended)
}

struct PickedGateway {
    id: Uuid,
    name: String,
    public_key: String,
    endpoint: String,
    address_pool: Option<IpNetwork>,
}

/// How long since a heartbeat before a gateway stops being offered. Several
/// times the longest shipped heartbeat interval, so one lost beat is nothing.
pub const GATEWAY_STALE_SECS: i64 = 60;

/// The least-loaded gateway that is alive, not draining and has room.
///
/// Load is the live peer count relative to capacity. Two simultaneous connects
/// may pick the same one and briefly exceed its capacity by a few; capacity is
/// a planning figure, not a security limit.
async fn pick_gateway(
    tx: &mut PgConnection,
    network_id: Uuid,
    avoid: Option<&str>,
) -> AppResult<PickedGateway> {
    let row: Option<(Uuid, String, String, String, Option<IpNetwork>)> = sqlx::query_as(
        r#"
        SELECT g.id, g.name, g.public_key, g.endpoint, g.address_pool
        FROM gateways g
        CROSS JOIN LATERAL (
            SELECT COUNT(*) AS peers FROM wireguard_peers p WHERE p.gateway_id = g.id
        ) load
        WHERE g.network_id = $1 AND NOT g.draining AND g.healthy
          AND g.last_heartbeat_at > NOW() - make_interval(secs => $2)
          AND load.peers < g.capacity
        ORDER BY g.public_key IS NOT DISTINCT FROM $3, load.peers::float8 / g.capacity, random()
        LIMIT 1
        "#,
    )
    .bind(network_id)
    .bind(GATEWAY_STALE_SECS as f64)
    .bind(avoid)
    .fetch_optional(tx)
    .await?;
    row.map(|r| PickedGateway {
        id: r.0,
        name: r.1,
        public_key: r.2,
        endpoint: r.3,
        address_pool: r.4,
    })
    .ok_or_else(|| {
        AppError::Unavailable("no gateway for this network is online with room to spare".into())
    })
}

pub async fn load_active_policies<'e, E>(db: E) -> AppResult<Vec<AccessPolicyDocument>>
where
    E: sqlx::PgExecutor<'e>,
{
    let rows: Vec<(serde_json::Value,)> = sqlx::query_as(
        r#"
        SELECT pv.document
        FROM policies p
        JOIN policy_versions pv ON pv.policy_id = p.id AND pv.version = p.current_version
        ORDER BY p.name
        "#,
    )
    .fetch_all(db)
    .await?;
    rows.into_iter()
        .map(|(doc,)| serde_json::from_value(doc).map_err(|e| AppError::Internal(e.into())))
        .collect()
}

async fn policy_meta(
    tx: &mut PgConnection,
    name: &str,
) -> AppResult<Option<(Uuid, i64, Option<String>)>> {
    Ok(
        sqlx::query_as("SELECT id, current_version, git_commit FROM policies WHERE name = $1")
            .bind(name)
            .fetch_optional(tx)
            .await?,
    )
}

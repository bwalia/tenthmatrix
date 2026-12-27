-- Scale to thousands of users per organisation, and make every way of losing
-- access reach the data plane.

-- Audit references ------------------------------------------------------------
-- audit_events pointed at users, devices and policies with ON DELETE SET NULL.
-- Deleting one of those therefore *updated* the audit log, which the
-- append-only trigger refuses — so nobody with history could be deleted, and
-- had it worked it would have broken the hash chain. History names what it
-- named at the time; the ids stay as plain values.
ALTER TABLE audit_events
    DROP CONSTRAINT IF EXISTS audit_events_user_id_fkey,
    DROP CONSTRAINT IF EXISTS audit_events_device_id_fkey,
    DROP CONSTRAINT IF EXISTS audit_events_policy_id_fkey;

-- Who switched an account off ---------------------------------------------------
-- The directory may restore an account it disabled itself. It must never undo
-- an administrator's decision, so the two are recorded apart.
ALTER TABLE users
    ADD COLUMN disabled_by TEXT CHECK (disabled_by IN ('admin', 'directory')),
    ADD COLUMN disabled_at TIMESTAMPTZ;

UPDATE users SET disabled_by = 'admin', disabled_at = updated_at WHERE active = FALSE;

ALTER TABLE devices ADD COLUMN revoked_at TIMESTAMPTZ;
UPDATE devices SET revoked_at = updated_at WHERE revoked;

-- Access promised to someone the directory does not know yet ----------------------
-- Applied, once, when directory sync first sees an active workspace member with
-- this address. Joining the workspace needs OpsAPI's own invitation, which is
-- what ties the address to the person; signing in never consults this table.
CREATE TABLE pending_access (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    email TEXT NOT NULL,
    group_names TEXT[] NOT NULL DEFAULT '{}',
    created_by TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    expires_at TIMESTAMPTZ NOT NULL
);
CREATE UNIQUE INDEX pending_access_email_idx ON pending_access (lower(email));

-- Gateways as a pool ------------------------------------------------------------
-- address_pool gives a gateway its own slice of the network, so the routers
-- behind it can send return traffic to the right gateway with a static route.
ALTER TABLE gateways
    ADD COLUMN capacity INTEGER NOT NULL DEFAULT 2500 CHECK (capacity > 0),
    ADD COLUMN draining BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN healthy BOOLEAN NOT NULL DEFAULT TRUE,
    ADD COLUMN peer_count INTEGER NOT NULL DEFAULT 0,
    ADD COLUMN applied_version BIGINT NOT NULL DEFAULT 0,
    ADD COLUMN address_pool CIDR;

-- Directory synchronisation state -------------------------------------------------
CREATE TABLE directory_sync (
    id BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (id),
    last_attempt_at TIMESTAMPTZ,
    last_success_at TIMESTAMPTZ,
    status TEXT NOT NULL DEFAULT 'never',
    message TEXT,
    members INTEGER NOT NULL DEFAULT 0,
    added INTEGER NOT NULL DEFAULT 0,
    disabled INTEGER NOT NULL DEFAULT 0,
    -- Set when a sync would have cut off implausibly many people and stopped to
    -- ask instead. An administrator approves exactly this many.
    held_removals INTEGER,
    approved_removals INTEGER
);
INSERT INTO directory_sync (id) VALUES (TRUE);

-- The assistant -------------------------------------------------------------------
CREATE TABLE assistant_conversations (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    messages JSONB NOT NULL DEFAULT '[]',
    turns INTEGER NOT NULL DEFAULT 0,
    -- Set while a reply is being written, so two requests cannot interleave.
    busy_until TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX assistant_conversations_user_idx ON assistant_conversations (user_id, updated_at DESC);

-- What the assistant has asked for. Nothing here has happened until an
-- administrator confirms it.
CREATE TABLE assistant_actions (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    conversation_id UUID NOT NULL REFERENCES assistant_conversations(id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    action JSONB NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'running', 'done', 'failed', 'rejected')),
    result JSONB,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    expires_at TIMESTAMPTZ NOT NULL,
    decided_at TIMESTAMPTZ
);
CREATE INDEX assistant_actions_conversation_idx ON assistant_actions (conversation_id, created_at);

-- Duplicate live tunnels ------------------------------------------------------------
-- WireGuard knows a peer by its key, so two live sessions for one device on one
-- gateway fight over a single peer. Keep the newest, then make it a rule.
UPDATE sessions s SET status = 'revoked'
WHERE s.status = 'active' AND EXISTS (
    SELECT 1 FROM sessions n
    WHERE n.device_id = s.device_id AND n.network_id = s.network_id AND n.status = 'active'
      AND (n.created_at, n.id) > (s.created_at, s.id));
UPDATE sessions SET status = 'expired' WHERE status = 'active' AND expires_at <= NOW();
DELETE FROM wireguard_peers p USING sessions s WHERE s.id = p.session_id AND s.status <> 'active';
-- Addresses held by sessions that had already ended were never given back.
DELETE FROM ipam_allocations a
WHERE a.session_id IS NULL
   OR EXISTS (SELECT 1 FROM sessions s WHERE s.id = a.session_id AND s.status <> 'active');
UPDATE gateways SET config_version = config_version + 1;

CREATE UNIQUE INDEX sessions_one_per_device_idx
    ON sessions (device_id, network_id) WHERE status = 'active';

-- Indexes for the paths that run per connect, per heartbeat and per page --------------
CREATE INDEX sessions_user_active_idx ON sessions (user_id) WHERE status = 'active';
CREATE INDEX sessions_gateway_active_idx ON sessions (gateway_id) WHERE status = 'active';
CREATE INDEX sessions_ip_active_idx ON sessions (assigned_ip) WHERE status = 'active';
CREATE INDEX sessions_expiry_idx ON sessions (expires_at) WHERE status = 'active';
CREATE INDEX sessions_created_idx ON sessions (created_at DESC);
CREATE INDEX wireguard_peers_gateway_idx ON wireguard_peers (gateway_id);
CREATE INDEX wireguard_peers_device_idx ON wireguard_peers (device_id);
CREATE INDEX ipam_allocations_session_idx ON ipam_allocations (session_id);
CREATE INDEX devices_user_idx ON devices (user_id);
CREATE INDEX device_certificates_device_idx ON device_certificates (device_id);
CREATE INDEX group_memberships_user_idx ON group_memberships (user_id);
CREATE INDEX access_tokens_user_idx ON access_tokens (user_id);
CREATE INDEX access_tokens_expiry_idx ON access_tokens (expires_at);
CREATE INDEX users_email_lower_idx ON users (lower(email));
CREATE INDEX audit_events_user_idx ON audit_events (user_id, seq DESC);

-- An address is claimed before its session row is written; both land together.
ALTER TABLE ipam_allocations
    DROP CONSTRAINT ipam_allocations_session_id_fkey,
    ADD CONSTRAINT ipam_allocations_session_id_fkey
        FOREIGN KEY (session_id) REFERENCES sessions(id) ON DELETE CASCADE
        DEFERRABLE INITIALLY DEFERRED;

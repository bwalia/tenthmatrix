# Administration

How an organisation of one to ten thousand people is run: who gets access, how it
is taken away, and what looks after itself.

One deployment serves one organisation. See
[ADR-0002](decisions/0002-multi-tenancy-config-first.md) for why.

## The dashboard

`https://<your control plane>/admin`. Sign in through your identity provider; the
account must have the admin role (`bootstrap.admin_emails`). If the provider
restricts redirect addresses, nothing extra is needed: it only ever sees
`/auth/oidc/callback`.

- **People**: search, filter by group or status, add, change groups, end tunnels,
  remove and restore access, for one person or up to 500 at once.
- **Gateways**: health, load, draining, capacity, address ranges.
- **Activity**: the audit log.
- **Assistant**: the same changes, by asking.

## The assistant

Administrators can ask, in the dashboard or the desktop app: "give sam@example.com
access to staging", "who is connected from sales?", "Priya's laptop was stolen".
On the command line: `vpn10x assistant ask "…"`.

**It cannot change anything.** It looks things up and proposes changes. Each
proposal is shown with the control plane's own description of what it would do and
everyone it affects, and happens only when the administrator who asked confirms it
within 15 minutes. What it can propose is a fixed list: onboard, offboard, restore,
change groups, disconnect, revoke or restore a device. It cannot make anyone an
administrator or change policies or gateways. Confirmed changes are in the audit log
under the administrator's name, marked as made through the assistant.

To switch it on, set `assistant.enabled` and `assistant.api_key` (Helm:
`config.assistant.enabled`, with `VPN10X_ASSISTANT_API_KEY` in the Secret). Set
`assistant.base_url` if API traffic must go through a proxy of yours.

**Before you do**, know what leaves your network. Whatever it looks up to answer is
sent to Anthropic's API: names, email addresses, group and device names, tunnel
addresses, audit events. Keys, tokens and VPN traffic are never sent. The default
model, `claude-opus-5-6`, requires 30-day data retention; an organisation with a
zero-retention agreement can set `assistant.model` to `claude-opus-5-5`. If a safety
filter declines a request, another Claude model answers it. Conversations are kept
in the database for 90 days after their last message. `assistant.daily_messages`
(200) limits each administrator, and so the bill.

## Following OpsAPI

With `identity.opsapi.sync.enabled`, the control plane reads the OpsAPI workspace
every five minutes:

| In OpsAPI | Here |
| --- | --- |
| Someone joins the workspace | An account, in the groups their roles map to |
| Leaves, is suspended or deactivated, or loses an allowed role | Access removed, tunnels ended |
| Comes back | Restored, unless an administrator here had removed them |
| Role changes | Mapped groups follow; tunnels no longer allowed end |

The API key needs the `users` scope in the workspace, and nothing more for sync. (With
`verify_on_connect`, which also asks OpsAPI on every connect, the requirements in
[OPSAPI.md](OPSAPI.md) apply too.)

Removal is driven by absence, so a bad answer could look like everyone leaving. If
OpsAPI is unreachable or its list is incomplete, nothing changes. If more than 10% of
people (and more than 5) would be removed at once, sync removes nobody and the
dashboard asks an administrator to approve that number.

**Onboarding someone who is not in OpsAPI yet** remembers their groups for 30 days and
grants them when they join. Inviting them to the workspace is done in OpsAPI: an API
key is not allowed to send invitations.

**Offboarding here removes VPN access only.** When someone leaves the company, deactivate
them in OpsAPI; the VPN follows.

An existing administrator account is never linked automatically, so that nobody who can
edit addresses in OpsAPI can take one over. It is linked when they sign in through OpsAPI.

### OpsAPI as the identity provider

```yaml
identity:
  admission: { provisioning: directory }
  oidc:
    issuer: "https://api.example.com"
    client_id: "…"
    client_secret: "${VPN10X_OIDC_CLIENT_SECRET}"
    subject_is_external_id: true
```

`subject_is_external_id` matches logins to accounts by OpsAPI user id, not by address.
Use it only with a provider whose `sub` is the id that sync (or SCIM) records.

## How quickly access ends

Offboarding, revoking a device, leaving a group and narrowing a policy all end tunnels
in the same database transaction that records them. Gateways collect changes on their
next heartbeat, so traffic stops within `control.heartbeat_secs` (10 seconds by default).
The dashboard shows a gateway as "Applying changes" until it has.

A gateway cut off from the control plane keeps its current tunnels until it reconnects.
Expiry is enforced by the control plane too, so the same applies.

## Growing to ten thousand people

Nothing here is needed for a small team: one gateway and the default network serve up to
about 250 devices.

| | Up to 250 | 2,500 | 10,000 |
| --- | --- | --- | --- |
| Network | `/24` | `/20` | `/18` or larger |
| Gateways | 1 (2 to survive losing one) | 2 | 5 or more |
| Control plane | 1 replica | 3 | 3 or more |

A device uses one address per network while connected. Reconnecting replaces the
previous tunnel; ended and expired tunnels give their address back.

**Several gateways on one network.** New connections go to the online gateway with the
most room. Give each gateway its own address range (dashboard, or `address_pool`), and
route each range to its gateway in your network; without that, replies may be sent to
the wrong one. Set capacity from what the hardware sustains: 2,500 is a starting
point, not a measurement. Clients on a failed gateway move when they reconnect; tunnels
do not fail over by themselves. To do maintenance, drain the gateway, then end its
tunnels when it suits.

**Rate limits.** Set `security.trusted_proxies` (Helm: `config.trustedProxies`) to your
ingress controller's addresses, or the whole organisation counts as one client. Limits
are then per public address, which an office shares: 20 sign-ins a minute, the default,
is too few for a thousand people arriving at nine. Raise `rate_limit.auth.requests`.

**Database.** Allow for `max_connections` × replicas connections in PostgreSQL.

**With `verify_on_connect`**, every connect asks OpsAPI first. Size OpsAPI for the
morning too, or rely on sync and turn it off; leavers are then caught within a sync
interval and not at once.

`cargo test --release -p vpn10x-control --test scale -- --ignored --nocapture` runs ten
thousand people through the control plane and prints timings on your hardware. It does not
measure WireGuard throughput.

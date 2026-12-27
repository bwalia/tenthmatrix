# 0007 — OpsAPI can be the OIDC provider

**Status:** accepted
**Date:** 2026-12-25

## Context

[ADR-0003](0003-opsapi-is-a-directory-not-a-provider.md) kept OpsAPI as the directory
only, because it had no OIDC provider and its tokens are signed with a shared secret.
It left building one as a separate project. That project now exists: OpsAPI serves
discovery, a JWKS, and the authorization-code flow with mandatory PKCE.

## Decision

OpsAPI may be configured as `identity.oidc.issuer`, like any other provider. Nothing in
VPN10x is specific to it except `subject_is_external_id`: its `sub` is the person's
OpsAPI id, which is also what directory sync records, so a login is matched by id and
not by email address.

## What still holds from ADR-0003

- VPN10x never holds `JWT_SECRET_KEY` and never validates OpsAPI's own session tokens.
  The id_token is ES256, signed with a key used for nothing else.
- Deprovisioning does not travel in tokens. Sync, and `verify_on_connect`, end access.
- Dex, Entra ID, Google and Keycloak keep working. OpsAPI is not required.

## Consequences

- With OpsAPI as both provider and directory, nobody new can sign in while it is down,
  and with `verify_on_connect` nobody can connect. Tunnels already up stay up.
- Signing in with a password in the app (ADR-0004) remains for OpsAPI versions without
  the provider.

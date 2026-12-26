# iOS and macOS

One WireGuard client for iPhone, iPad and Mac: a SwiftUI app, a packet tunnel
extension running the real wireguard-go, and the same control-plane API the CLI
uses. The Mac app is built from the same sources (`VPN10xMac`,
`VPN10xMacTunnel`) as a sandboxed app with the tunnel as an app extension.

People sign in with OpsAPI — email, password and the emailed code — or in the
browser, whichever `GET /auth/methods` says the control plane offers. With
OpsAPI, the control plane admits only active members of the workspace who hold
one of `identity.opsapi.allowed_roles`, and checks again on every connect
([OPSAPI.md](OPSAPI.md#signing-in-with-an-opsapi-account)).

```text
VPN10x (app)  ──▶ control plane          sign in, register, create session
      │
      └──▶ VPN10xTunnel (NEPacketTunnelProvider) ──▶ WireGuardKit ──▶ wireguard-go
```

The app does what needs a person: signing in and choosing a network. The
extension opens the session itself, renews it before it expires, moves to
another gateway when one stops answering, and ends the tunnel with a reason when
access is taken away. It has to, because iOS suspends the app soon after it
leaves the screen. The rules are the same as in the Android and desktop clients.

See [apps/vpn10x-apple/README.md](../apps/vpn10x-apple/README.md) for building it.

## Deployment prerequisites

**The control plane must allow the app's callback scheme.** A phone cannot
listen on loopback the way the desktop client does, so it registers a
private-use URI scheme and is sent back through that — RFC 8252 section 7.1.
Nothing is accepted unless it is named:

```yaml
identity:
  oidc:
    native_schemes:
      - io.vpn10x.zerotrust
```

An empty list — the default — means no mobile client can complete a login,
which is the right default for a deployment that does not have one. Private-use
schemes are first come, first served: a second app can register the same one.
PKCE makes an intercepted code worthless without the verifier, and the allowlist
means an operator still decides which apps may collect a login at all.

Schemes must be derived from a domain name you control. `io.vpn10x.zerotrust` is
accepted; `vpn10x` is refused, because a bare word is squattable in a way a
reverse-domain name is not. The validator runs at startup, so a scheme nobody
can safely accept stops the deployment rather than failing one login at a time.

**Apple must grant the Network Extension entitlement.**
`com.apple.developer.networking.networkextension` with `packet-tunnel-provider`
is issued per App ID through the developer portal on a paid account. Without it
the extension will not load on a device, and there is no way to work around that
or to test it on a simulator.

## Device posture on iOS

The signal names match the agent's, because a policy naming `disk_encryption`
has to mean the same thing whichever client answers it. What iOS lets an app
observe is narrower than macOS, and the difference is reported rather than
papered over.

| Signal | iOS | Note |
| --- | --- | --- |
| `disk_encryption` | pass / fail | Whether a device passcode is set |
| `device_management` | pass / unknown | Managed app configuration present |
| `firewall` | unsupported | There is no host firewall on iOS |
| `os_version`, `agent_version` | pass | Informational |

**`disk_encryption` is really "is there a passcode".** iOS encrypts the file
system unconditionally, so asking whether the disk is encrypted always answers
yes and tells you nothing. What decides whether data is protected at rest is the
passcode: without one, the Data Protection class keys are available whenever the
device is powered on. An administrator reading an audit log should not read this
signal as FileVault, and the detail string says so.

**`device_management` is `unknown` when absent, never `fail`.** There is no
public API that reports MDM enrolment. The closest an app can get is a managed
app configuration, which an MDM server can push. Its presence proves enrolment;
its absence proves nothing, because an enrolled device whose administrator never
pushed a configuration is indistinguishable from an unenrolled one. Since
`compliant: true` denies on `unknown`, a fleet of iOS devices will fail a blanket
compliance check until the MDM pushes something. Either push a configuration, or
name the signals that matter:

```yaml
spec:
  device:
    requiredSignals:
      - disk_encryption
```

**On a Mac** the app is sandboxed and cannot run `fdesetup` or read the
application firewall the way the CLI agent can, so `disk_encryption` and
`firewall` are `unknown`; `device_management` is read as on iOS. Policies that
require FileVault by name will refuse the Mac app until an MDM-backed signal is
available, and should keep such Macs on the CLI.

See [Posture](POSTURE.md) for how the results are evaluated, and for the limit
that applies to all of this: every signal is the endpoint's own account of
itself.

## What has not been proven

The app compiles, the extension links wireguard-go, and everything testable off
a device is tested — kit tests covering the wire format, OpsAPI sign-in, PKCE against the RFC
vector, key handling, posture and validation.

The extension's renewal, reconnection and the assistant screen were written
without a Mac: the shared code that decides those things is tested, but the app
and extension have to be compiled and tried by whoever builds them next.

Nobody has watched it carry a packet. Network Extensions do not load in the
Simulator, so the tunnel can only be exercised on a physical device with the
entitlement granted and a gateway to reach. That is the next thing to do, and
until it is done this is a client that builds rather than a client that works.

The Mac build has no simulator in the way — its tunnel extension links the
universal wireguard-go and the app launches — but it equally needs signing
against App IDs with the Network Extension capability before macOS will load
the extension, and nobody has watched that carry a packet either.

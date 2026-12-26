# Desktop

> **On a Mac there are two clients.** The native app in `apps/vpn10x-apple`
> (`VPN10xMac`) is the same SwiftUI app as iPhone and iPad, with a packet
> tunnel extension and OpsAPI sign-in; it is the one for the Mac App Store /
> TestFlight. This Tauri app remains the client for Linux and Windows, and for
> Macs whose policy needs the CLI's FileVault and firewall checks, which a
> sandboxed app cannot make. See [IOS.md](IOS.md).

The desktop app (`apps/vpn10x-desktop`) is a Tauri window over the CLI:

```text
vpn10x-desktop → vpn10x CLI → vpn10x-agent → control plane
                     ↘ wg-quick (elevated once per connection)
```

The GUI holds no state. Every field it shows comes from `vpn10x status --json`, and
every button runs a CLI command — so "connected" has one implementation and the
window cannot disagree with `vpn10x status` in a terminal.

There are three ways in. **Sign in with browser** to a control plane (its URL
is entered on the first screen); **Sign in with OpsAPI** — email, password and
the emailed code — when that control plane offers it (see
[OPSAPI.md](OPSAPI.md#signing-in-with-an-opsapi-account)); or **Import WireGuard
config** to connect straight to an existing WireGuard server with the `.conf`
its administrator issued — no control plane needed. Configs exported by the
official WireGuard apps import as they are, including Windows ones with a byte
order mark and CRLF line endings. Either way, Connect and Disconnect do the same thing:
see [CLIENT.md](CLIENT.md#connecting-with-a-wireguard-config). The dashboard
also manages [DNS overrides](DNS.md).

The GUI never runs as root. Connect and disconnect pass `--gui`, which tells the
agent that there is no terminal for `sudo` to prompt on and it should ask macOS
for the privilege through Authorization Services instead. Only the `wg-quick`
invocation, the [helper](CLIENT.md#privilege) that lasts as long as the connection,
and, for DNS overrides, writing `/etc/resolver` are elevated.

The released app bundles the `vpn10x` CLI at `Contents/MacOS/vpn10x` and uses that
copy first, so it never runs a different version from whatever is on `PATH`.
`make app` in `apps/vpn10x-desktop` builds both.

`src-tauri` is its own cargo workspace. Tauri links the platform webview —
WebKit on macOS, webkit2gtk on Linux — which the control plane has no reason to
depend on and the CI runner has no reason to install, so it is kept out of the
root lockfile and out of the supply-chain check that covers the shipped
services.

See [apps/vpn10x-desktop/README.md](../apps/vpn10x-desktop/README.md) for development
setup and how the app locates the CLI.

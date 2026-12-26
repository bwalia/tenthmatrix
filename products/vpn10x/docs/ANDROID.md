# Android

The VPN10x app for Android phones and tablets (Android 8 and later): Kotlin,
Jetpack Compose, and the WireGuard project's own tunnel library, which runs
wireguard-go. It is in `apps/vpn10x-android`.

People enter the VPN address once (or a device manager sets it), sign in with
OpsAPI or the browser, and press Connect. The app then keeps the connection up:

| When | The app |
|---|---|
| A session is about to expire | Opens the next one, without a prompt |
| The gateway stops answering | Asks for another gateway and moves to it. About 35 seconds while the tunnel is in use; up to 3½ minutes if nothing is being sent |
| There is no network | Waits, and says so |
| Access is taken away | Ends the tunnel, and says why. The gateway has already stopped the traffic by then |
| The phone restarts, with "Always-on VPN" set | Connects by itself |

Administrators also get the assistant, if the control plane has it. There is a
Quick Settings tile.

## The control plane

Browser sign-in returns to the app through `io.vpn10x.zerotrust://callback`, the
same scheme the iPhone app uses, so it has to be allowed:

```yaml
identity:
  oidc:
    native_schemes: ["io.vpn10x.zerotrust"]
```

## Managed devices

The app reads one managed configuration value:

| Key | Value |
|---|---|
| `control_plane_url` | `https://vpn.example.com`. People can't change it. |

Turn on "Always-on VPN" for `io.vpn10x.zerotrust.android` in the device manager
to connect at start-up. Don't also choose "Block connections without VPN": the
app itself stays outside the tunnel, so that it can find another gateway when
one fails, and Android would then block it.

## What it stores

The access token and one WireGuard key per person are encrypted with a key in
the Android Keystore, and are left out of backups. Plain HTTP is refused, except
to the phone itself for development.

## Building

Needs JDK 21 and the Android SDK.

```sh
cd apps/vpn10x-android
./gradlew testDebugUnitTest lintRelease assembleDebug
```

`assembleRelease` signs with the key named by `VPN10X_ANDROID_KEYSTORE`,
`VPN10X_ANDROID_KEYSTORE_PASSWORD`, `VPN10X_ANDROID_KEY_ALIAS` and
`VPN10X_ANDROID_KEY_PASSWORD`, and leaves the APK unsigned without them.

## Testing against a real gateway

`LiveTest` drives the app on a device or emulator: it signs in, connects, reaches
a private host by name, disconnects, and checks that the host can no longer be
reached. It needs a control plane with development sign-in on, a gateway, and a
device with a screen lock if the policy requires encryption.

```sh
./gradlew installDebug installDebugAndroidTest
adb reverse tcp:8080 tcp:8080
adb shell pm clear io.vpn10x.zerotrust.android
adb shell am instrument -w -e controlPlane http://127.0.0.1:8080 \
  -e privateHost wiki.internal.example.com \
  io.vpn10x.zerotrust.android.test/androidx.test.runner.AndroidJUnitRunner
```

package io.vpn10x.zerotrust

import android.app.Application
import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.VpnService
import android.os.Build
import com.wireguard.android.backend.GoBackend
import com.wireguard.android.backend.Tunnel
import com.wireguard.config.Config
import com.wireguard.config.InetEndpoint
import com.wireguard.config.InetNetwork
import com.wireguard.config.Interface
import com.wireguard.config.Peer
import com.wireguard.crypto.Key
import com.wireguard.crypto.KeyPair
import io.vpn10x.zerotrust.core.ApiError
import io.vpn10x.zerotrust.core.ControlPlane
import io.vpn10x.zerotrust.core.CreateSession
import io.vpn10x.zerotrust.core.CreatedSession
import io.vpn10x.zerotrust.core.Health
import io.vpn10x.zerotrust.core.Network
import io.vpn10x.zerotrust.core.RegisterDevice
import io.vpn10x.zerotrust.core.Stall
import io.vpn10x.zerotrust.core.WireGuardConfig
import io.vpn10x.zerotrust.core.isTemporary
import java.net.InetAddress
import kotlin.random.Random
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

sealed interface Link {
    data object Off : Link

    /** [reason] says what is being waited for, when it isn't the first try. */
    data class Connecting(val network: String?, val reason: String? = null) : Link

    data class On(val network: String, val address: String, val since: Long, val received: Long = 0, val sent: Long = 0) : Link
}

/**
 * The tunnel, and keeping it up: one coroutine runs from "turn it on" to "turn
 * it off", through expiring sessions and gateways that go away.
 */
class Vpn(
    private val app: Application,
    private val store: Store,
    private val scope: CoroutineScope,
    /** Told when the VPN stops for a reason the person has to know about. */
    private val stopped: (ApiError) -> Unit,
) {
    private val state = MutableStateFlow<Link>(Link.Off)
    val link: StateFlow<Link> = state

    private val backend = GoBackend(app)
    private val tunnel = object : Tunnel {
        override fun getName() = "vpn10x"
        override fun onStateChange(newState: Tunnel.State) {
            // Down while the person wants it up: another VPN app took over, or
            // it was turned off in Android's settings. Don't fight either.
            if (newState == Tunnel.State.DOWN && !replacing && state.value is Link.On) scope.launch { off() }
        }
    }

    @Volatile private var replacing = false
    private var keeper: Job? = null
    private val switching = Mutex()

    init {
        // Android starts the service itself for always-on, and after killing it.
        GoBackend.setAlwaysOnCallback { scope.launch { if (store.token != null) on() } }
    }

    /** Non-null when Android still has to ask the person about VPNs. */
    fun consentNeeded() = VpnService.prepare(app)

    suspend fun on(network: Network? = null) = switching.withLock {
        network?.let { store.networkId = it.id }
        keeper?.cancelAndJoin()
        store.wanted = true
        state.value = Link.Connecting(network?.name)
        keeper = scope.launch { keep() }
    }

    suspend fun off() = switching.withLock {
        store.wanted = false
        keeper?.cancelAndJoin()
        keeper = null
        down()
        val plane = plane()
        val session = store.sessionId
        store.sessionId = null
        // The gateway forgets this device now, not when the session runs out.
        // Being offline must not keep anyone from turning a VPN off.
        if (plane != null && session != null) scope.launch { runCatching { plane.endSession(session) } }
    }

    private fun plane(): ControlPlane? = store.controlPlane?.let { ControlPlane(it, store.token) }

    private suspend fun keep() {
        var attempt = 0
        var dead: String? = null
        while (true) {
            try {
                val (name, created) = establish(dead)
                val end = watch(name, created)
                dead = if (end.renewing) null else created.wireguard.peerPublicKey
                if (end.answered) attempt = 0
                if (end.renewing) continue
                state.value = Link.Connecting(name, "Reconnecting")
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                val fatal = e as? ApiError ?: ApiError(0, e.message ?: "The tunnel could not start.")
                if (!e.isTemporary()) {
                    withContext(NonCancellable) {
                        store.wanted = false
                        store.sessionId = null
                        down()
                        stopped(fatal)
                    }
                    return
                }
                val reason = if (online()) "Waiting for the server" else "Waiting for a network"
                state.value = Link.Connecting((state.value as? Link.Connecting)?.network, reason)
            }
            delay(Health.backoffMs(attempt++, Random.nextDouble()))
        }
    }

    private suspend fun establish(dead: String?): Pair<String, CreatedSession> {
        val plane = plane() ?: throw ApiError(401, "Sign in first.")
        val networks = plane.networks()
        val network = networks.firstOrNull { it.id == store.networkId } ?: networks.firstOrNull()
            ?: throw ApiError(0, "No networks are set up yet. Ask your administrator.")
        if (state.value is Link.Connecting) {
            state.value = Link.Connecting(network.name, (state.value as Link.Connecting).reason)
        }
        val keys = store.keyPair()
        val posture = Posture.collect(app)
        // Registering again is how a device keeps its record current; it is the
        // same device while its key is the same.
        val device = plane.register(describe(keys, posture)).device
        val created = plane.connect(CreateSession(network.id, device.id, posture, dead))
        store.sessionId = created.session.id
        store.networkId = network.id
        up(config(created.wireguard, keys))
        return network.name to created
    }

    private fun describe(keys: KeyPair, posture: List<io.vpn10x.zerotrust.core.PostureSignal>) = RegisterDevice(
        name = "${Build.MANUFACTURER} ${Build.MODEL}".trim(),
        platform = "android",
        osVersion = Build.VERSION.RELEASE,
        agentVersion = BuildConfig.VERSION_NAME,
        wireguardPublicKey = keys.publicKey.toBase64(),
        posture = posture,
    )

    private class Ended(val answered: Boolean, val renewing: Boolean)

    /** Returns when the tunnel needs replacing. */
    private suspend fun watch(name: String, created: CreatedSession): Ended {
        val peer = Key.fromBase64(created.wireguard.peerPublicKey)
        val since = System.currentTimeMillis()
        var answered = false
        val stall = Stall()
        while (true) {
            val seen = withContext(Dispatchers.IO) { backend.getStatistics(tunnel).peer(peer) }
            val handshake = seen?.latestHandshakeEpochMillis ?: 0
            if (handshake > 0) answered = true
            // "Connected" is said when the gateway has answered, not before.
            state.value = if (answered) {
                Link.On(name, created.session.assignedIp, since, seen?.rxBytes ?: 0, seen?.txBytes ?: 0)
            } else {
                Link.Connecting(name, "Reaching the gateway")
            }
            val now = System.currentTimeMillis()
            val next = Health.next(now, since, handshake, created.session.expiresAtMillis)
            val stalled = stall.check(now, seen?.rxBytes ?: 0, seen?.txBytes ?: 0) && answered
            // With no network the tunnel is not at fault, and will resume by itself.
            if (next == Health.Next.RENEW || ((stalled || next == Health.Next.RECONNECT) && online())) {
                return Ended(answered, next == Health.Next.RENEW)
            }
            delay(if (answered) 2_000 else 300)
        }
    }

    private fun config(gateway: WireGuardConfig, keys: KeyPair): Config = Config.Builder()
        .setInterface(
            Interface.Builder()
                .setKeyPair(keys)
                .addAddress(InetNetwork.parse(gateway.interfaceAddress))
                .addDnsServers(gateway.dns.mapNotNull { runCatching { InetAddress.getByName(it) }.getOrNull() })
                // Renewing must still work when the gateway behind the tunnel is
                // the thing that died.
                .excludeApplication(app.packageName)
                .build(),
        )
        .addPeer(
            Peer.Builder()
                .setPublicKey(Key.fromBase64(gateway.peerPublicKey))
                .setEndpoint(InetEndpoint.parse(gateway.peerEndpoint))
                .addAllowedIps(gateway.allowedIps.map(InetNetwork::parse))
                .setPersistentKeepalive(gateway.persistentKeepalive)
                .build(),
        )
        .build()

    private suspend fun up(config: Config) = withContext(Dispatchers.IO + NonCancellable) {
        replacing = true
        try {
            backend.setState(tunnel, Tunnel.State.UP, config)
        } finally {
            replacing = false
        }
    }

    private suspend fun down() {
        withContext(Dispatchers.IO + NonCancellable) {
            replacing = true
            try {
                runCatching { backend.setState(tunnel, Tunnel.State.DOWN, null) }
            } finally {
                replacing = false
            }
        }
        state.value = Link.Off
    }

    private fun online(): Boolean {
        val manager = app.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
        // This app is outside its own tunnel, so this is the real network.
        return manager.getNetworkCapabilities(manager.activeNetwork)
            ?.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) == true
    }
}

private fun Interface.Builder.addDnsServers(servers: List<InetAddress>) = apply { servers.forEach(::addDnsServer) }
private fun Peer.Builder.addAllowedIps(ranges: List<InetNetwork>) = apply { ranges.forEach(::addAllowedIp) }

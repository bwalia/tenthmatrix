package io.vpn10x.zerotrust

import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.ComponentName
import android.content.Intent
import android.net.Uri
import android.service.quicksettings.TileService
import io.vpn10x.zerotrust.core.ApiError
import io.vpn10x.zerotrust.core.AssistantReply
import io.vpn10x.zerotrust.core.BrowserSignIn
import io.vpn10x.zerotrust.core.ControlPlane
import io.vpn10x.zerotrust.core.Http
import io.vpn10x.zerotrust.core.Network
import io.vpn10x.zerotrust.core.OpsApi
import io.vpn10x.zerotrust.core.Pkce
import io.vpn10x.zerotrust.core.PostureSignal
import io.vpn10x.zerotrust.core.Proposal
import io.vpn10x.zerotrust.core.SignInMethods
import io.vpn10x.zerotrust.core.TokenResponse
import io.vpn10x.zerotrust.core.controlPlaneUrl
import java.io.IOException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.distinctUntilChangedBy
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

class Vpn10xApp : Application() {
    lateinit var model: Model
        private set

    override fun onCreate() {
        super.onCreate()
        model = Model(this)
    }
}

sealed interface ChatItem {
    data class Mine(val text: String) : ChatItem
    data class Theirs(val text: String) : ChatItem
    data class Card(val proposal: Proposal, val busy: Boolean = false) : ChatItem
}

data class Ui(
    val controlPlane: String? = null,
    val managed: Boolean = false,
    val methods: SignInMethods? = null,
    val codeFor: OpsApi.CodeNeeded? = null,
    val email: String? = null,
    val networks: List<Network> = emptyList(),
    val network: Network? = null,
    val posture: List<PostureSignal> = emptyList(),
    val assistant: Boolean = false,
    val chat: List<ChatItem> = emptyList(),
    val busy: Boolean = false,
    val error: String? = null,
) {
    val signedIn get() = email != null
}

/** Everything the screens show. Lives as long as the process, as the tunnel does. */
class Model(private val app: Application) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val store = Store(app)
    private val state = MutableStateFlow(Ui())
    val ui: StateFlow<Ui> = state
    val vpn = Vpn(app, store, scope, ::vpnStopped)
    private var conversation: String? = null

    init {
        val managed = Posture.managedControlPlane(app)?.let(::controlPlaneUrl)
        if (managed != null && managed != store.controlPlane) {
            store.token = null
            store.controlPlane = managed
        }
        state.update {
            it.copy(
                controlPlane = store.controlPlane,
                managed = managed != null,
                email = store.email.takeIf { store.token != null },
                posture = Posture.collect(app),
            )
        }
        scope.launch {
            vpn.link.distinctUntilChangedBy { it::class }.collect {
                TileService.requestListeningState(app, ComponentName(app, VpnTile::class.java))
            }
        }
        refresh()
        // Killed while connected: pick up where things were.
        if (store.wanted && store.token != null && vpn.consentNeeded() == null) scope.launch { vpn.on() }
    }

    private fun plane() = ControlPlane(checkNotNull(store.controlPlane), store.token)

    /** Whatever may have changed while nobody was looking. */
    fun refresh() {
        state.update { it.copy(posture = Posture.collect(app)) }
        if (store.controlPlane == null) return
        if (state.value.signedIn) loadAccount() else if (state.value.methods == null) loadMethods()
    }

    private fun loadMethods() = quietly { state.update { it.copy(methods = plane().signInMethods()) } }

    private fun loadAccount() = quietly {
        val networks = plane().networks()
        state.update { ui ->
            ui.copy(networks = networks, network = networks.firstOrNull { it.id == store.networkId } ?: networks.firstOrNull())
        }
        val admin = plane().admin()
        state.update { it.copy(assistant = admin?.assistant == true) }
    }

    fun useControlPlane(typed: String) {
        val url = controlPlaneUrl(typed)
        if (url == null) {
            state.update { it.copy(error = "Enter your company's VPN address, such as vpn.example.com.") }
            return
        }
        busily {
            val methods = ControlPlane(url).signInMethods()
            store.controlPlane = url
            state.update { it.copy(controlPlane = url, methods = methods) }
        }
    }

    fun forgetControlPlane() {
        store.controlPlane = null
        state.update { it.copy(controlPlane = null, methods = null, codeFor = null, error = null) }
    }

    val devSignInOffered get() = BuildConfig.DEBUG && state.value.controlPlane?.let(Http::isLocal) == true

    fun devSignIn(email: String) = busily { signedIn(plane().devLogin(email)) }

    /** The page to open. What comes back is worthless without the verifier kept here. */
    fun browserSignIn(): Uri {
        val pkce = Pkce()
        store.verifier = pkce.verifier
        return Uri.parse(BrowserSignIn.url(checkNotNull(store.controlPlane), pkce.challenge))
    }

    fun browserReturned(callback: Uri) {
        // Any app can send this link; only a sign-in started here has a verifier.
        val verifier = store.verifier ?: return
        store.verifier = null
        val code = callback.getQueryParameter("code")
        val refusal = callback.getQueryParameter("error")
        when {
            refusal == "access_denied" -> state.update { it.copy(error = "Sign-in was cancelled.") }
            refusal != null || code.isNullOrEmpty() -> state.update { it.copy(error = "Sign-in did not finish. Try again.") }
            else -> busily { signedIn(plane().exchange(code, verifier)) }
        }
    }

    fun opsApiSignIn(email: String, password: String) = busily {
        val url = checkNotNull(state.value.methods?.opsapi).url
        when (val step = OpsApi(url).begin(email, password)) {
            is OpsApi.Token -> signedIn(plane().exchangeOpsApi(step.token))
            is OpsApi.CodeNeeded -> state.update { it.copy(codeFor = step) }
        }
    }

    fun opsApiCode(code: String) = busily {
        val waiting = checkNotNull(state.value.codeFor)
        val url = checkNotNull(state.value.methods?.opsapi).url
        signedIn(plane().exchangeOpsApi(OpsApi(url).verify(waiting.challenge, code)))
    }

    fun cancelCode() = state.update { it.copy(codeFor = null, error = null) }

    private fun signedIn(token: TokenResponse) {
        store.token = token.accessToken
        store.email = token.email
        conversation = null
        state.update { it.copy(email = token.email, codeFor = null, chat = emptyList(), networks = emptyList(), network = null) }
        loadAccount()
    }

    fun signOut() {
        val plane = plane()
        scope.launch {
            vpn.off()
            runCatching { plane.signOut() }
        }
        forgetSignIn(null)
    }

    private fun forgetSignIn(error: String?) {
        store.token = null
        conversation = null
        state.update {
            it.copy(email = null, networks = emptyList(), network = null, assistant = false, chat = emptyList(), error = error)
        }
        loadMethods()
    }

    fun choose(network: Network) {
        state.update { it.copy(network = network) }
        store.networkId = network.id
        if (vpn.link.value !is Link.Off) connect()
    }

    fun connect() {
        state.update { it.copy(error = null) }
        scope.launch { vpn.on(state.value.network) }
    }

    fun disconnect() {
        scope.launch { vpn.off() }
    }

    fun consentRefused() = state.update {
        it.copy(error = "Android needs your permission to connect. If it didn't ask, another VPN app may be set to always on.")
    }

    fun noBrowser() = state.update { it.copy(error = "Signing in needs a web browser, and none is installed.") }

    fun dismissError() = state.update { it.copy(error = null) }

    private fun vpnStopped(why: ApiError) {
        if (why.status == 401) forgetSignIn(why.message) else state.update { it.copy(error = why.message) }
        notify(why.message.orEmpty())
    }

    private fun notify(text: String) {
        val manager = app.getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(
            NotificationChannel("stopped", app.getString(R.string.channel_stopped), NotificationManager.IMPORTANCE_DEFAULT),
        )
        val open = PendingIntent.getActivity(
            app, 0, Intent(app, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        // Without the permission Android drops this; the app says it too.
        manager.notify(
            1,
            android.app.Notification.Builder(app, "stopped")
                .setSmallIcon(R.drawable.ic_shield)
                .setContentTitle(app.getString(R.string.disconnected_title))
                .setContentText(text)
                .setStyle(android.app.Notification.BigTextStyle().bigText(text))
                .setContentIntent(open)
                .setAutoCancel(true)
                .build(),
        )
    }

    fun ask(message: String) {
        state.update { it.copy(chat = it.chat + ChatItem.Mine(message)) }
        busily {
            val reply: AssistantReply = plane().ask(conversation, message)
            conversation = reply.conversationId
            state.update { it.copy(chat = it.chat + ChatItem.Theirs(reply.text) + reply.proposals.map { p -> ChatItem.Card(p) }) }
        }
    }

    fun decide(proposal: Proposal, yes: Boolean) {
        replace(ChatItem.Card(proposal, busy = true))
        scope.launch {
            val after = try {
                if (yes) plane().confirm(proposal.id) else proposal.also { plane().reject(it.id) }.copy(status = "rejected")
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                fail(e)
                proposal
            }
            replace(ChatItem.Card(after))
        }
    }

    private fun replace(card: ChatItem.Card) = state.update { ui ->
        ui.copy(chat = ui.chat.map { if (it is ChatItem.Card && it.proposal.id == card.proposal.id) card else it })
    }

    fun newConversation() {
        conversation = null
        state.update { it.copy(chat = emptyList()) }
    }

    private fun busily(work: suspend () -> Unit) {
        if (state.value.busy) return
        state.update { it.copy(busy = true, error = null) }
        scope.launch {
            try {
                work()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                fail(e)
            } finally {
                state.update { it.copy(busy = false) }
            }
        }
    }

    /** For what nobody pressed a button for: being offline is not worth an error. */
    private fun quietly(work: suspend () -> Unit) {
        scope.launch {
            try {
                work()
            } catch (e: CancellationException) {
                throw e
            } catch (_: IOException) {
            } catch (e: Exception) {
                fail(e)
            }
        }
    }

    private suspend fun fail(e: Exception) {
        if (e is ApiError && e.status == 401 && state.value.signedIn) {
            vpn.off()
            forgetSignIn(e.message)
            return
        }
        val text = if (e is IOException) "The server could not be reached. Check your connection and the address." else e.message
        state.update { it.copy(error = text ?: "Something went wrong. Try again.") }
    }
}

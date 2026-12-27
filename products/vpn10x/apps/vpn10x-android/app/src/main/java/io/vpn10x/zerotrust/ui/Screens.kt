package io.vpn10x.zerotrust.ui

import android.text.format.DateUtils
import android.text.format.Formatter
import androidx.activity.compose.BackHandler
import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.contentType
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.vpn10x.zerotrust.BuildConfig
import io.vpn10x.zerotrust.ChatItem
import io.vpn10x.zerotrust.Link
import io.vpn10x.zerotrust.Model
import io.vpn10x.zerotrust.R
import io.vpn10x.zerotrust.Ui
import io.vpn10x.zerotrust.core.Http
import kotlinx.coroutines.delay

/** What only the activity can do. */
class Actions(val toggle: () -> Unit, val browserSignIn: () -> Unit, val vpnSettings: () -> Unit)

private val light = lightColorScheme(
    primary = Color(0xFF2457D6), onPrimary = Color.White, background = Color(0xFFF5F6F8), surface = Color.White,
    onSurface = Color(0xFF16181D), onSurfaceVariant = Color(0xFF59606C), outlineVariant = Color(0xFFDFE2E7),
    error = Color(0xFFB42318), tertiary = Color(0xFF1B7F3B), secondary = Color(0xFF8A5A00),
)
private val dark = darkColorScheme(
    primary = Color(0xFF8FB0FF), onPrimary = Color(0xFF0B1F52), background = Color(0xFF111318), surface = Color(0xFF1B1E25),
    onSurface = Color(0xFFECEEF2), onSurfaceVariant = Color(0xFFA5ACB8), outlineVariant = Color(0xFF333842),
    error = Color(0xFFFF9C92), tertiary = Color(0xFF6BD58B), secondary = Color(0xFFE9B95A),
)

@Composable
fun Screens(ui: Ui, link: Link, model: Model, actions: Actions) {
    var page by rememberSaveable { mutableStateOf("home") }
    MaterialTheme(colorScheme = if (isSystemInDarkTheme()) dark else light) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
            Box(Modifier.safeDrawingPadding().imePadding(), contentAlignment = Alignment.TopCenter) {
                val width = Modifier.widthIn(max = 560.dp).fillMaxSize()
                BackHandler(page != "home") { page = "home" }
                when {
                    !ui.signedIn -> SignIn(ui, model, actions, width)
                    page == "assistant" && ui.assistant -> Assistant(ui, model, width) { page = "home" }
                    page == "settings" -> SettingsPage(ui, model, actions, width) { page = "home" }
                    else -> Home(ui, link, model, actions, width) { page = it }
                }
            }
        }
    }
}

@Composable
private fun SignIn(ui: Ui, model: Model, actions: Actions, modifier: Modifier) {
    Column(
        modifier.verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Spacer(Modifier.height(24.dp))
        Shield(MaterialTheme.colorScheme.primary, 56)
        val code = ui.codeFor
        val url = ui.controlPlane
        when {
            code != null -> {
                Title("Check your email")
                Muted("We sent a sign-in code to ${code.email}.")
                var text by remember { mutableStateOf("") }
                Field(text, { text = it }, "Code", KeyboardType.Number, ContentType.SmsOtpCode) { model.opsApiCode(text) }
                Problem(ui, model)
                Primary("Continue", ui.busy, text.isNotBlank()) { model.opsApiCode(text) }
                TextButton(model::cancelCode) { Text("Start again") }
            }
            url == null -> {
                Title("Connect to your company")
                Muted("Enter the VPN address your administrator gave you.")
                var text by rememberSaveable { mutableStateOf("") }
                Field(text, { text = it }, "VPN address", KeyboardType.Uri) { model.useControlPlane(text) }
                Problem(ui, model)
                Primary("Continue", ui.busy, text.isNotBlank()) { model.useControlPlane(text) }
            }
            else -> {
                Title("Sign in")
                Muted(Http.host(url) ?: url)
                val methods = ui.methods
                if (methods?.opsapi != null) {
                    var email by rememberSaveable { mutableStateOf("") }
                    var password by remember { mutableStateOf("") }
                    val ready = email.isNotBlank() && password.isNotEmpty()
                    val go = { if (ready) model.opsApiSignIn(email, password) }
                    Field(email, { email = it }, "Email", KeyboardType.Email, ContentType.Username, ImeAction.Next)
                    Field(password, { password = it }, "Password", KeyboardType.Password, ContentType.Password, onDone = go)
                    Problem(ui, model)
                    Primary("Sign in", ui.busy, ready, go)
                    if (methods.oidc) OutlinedButton(actions.browserSignIn, Modifier.fillMaxWidth().heightIn(min = 52.dp)) { Text("Sign in with your browser") }
                } else {
                    Problem(ui, model)
                    if (methods != null) {
                        Primary("Sign in with your browser", ui.busy, true, actions.browserSignIn)
                    } else {
                        Primary("Try again", ui.busy, true) { model.useControlPlane(url) }
                    }
                }
                if (model.devSignInOffered) {
                    var email by rememberSaveable { mutableStateOf("") }
                    HorizontalDivider()
                    Muted("Development")
                    Field(email, { email = it }, "Development email", KeyboardType.Email) { model.devSignIn(email) }
                    OutlinedButton({ model.devSignIn(email) }, enabled = email.isNotBlank()) { Text("Development sign-in") }
                }
                if (!ui.managed) TextButton(model::forgetControlPlane) { Text("Use another address") }
            }
        }
    }
}

@Composable
private fun Home(ui: Ui, link: Link, model: Model, actions: Actions, modifier: Modifier, go: (String) -> Unit) {
    val colors = MaterialTheme.colorScheme
    Column(
        modifier.verticalScroll(rememberScrollState()).padding(horizontal = 20.dp, vertical = 8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text("VPN10x", Modifier.weight(1f).semantics { heading() }, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleLarge)
            if (ui.assistant) TextButton({ go("assistant") }) { Text("Assistant") }
            TextButton({ go("settings") }) { Text("Settings") }
        }
        Spacer(Modifier.height(36.dp))

        val (title, detail) = when (link) {
            is Link.Off -> "Not connected" to "Your traffic is not going through the VPN"
            is Link.Connecting -> (if (link.reason == "Reconnecting") "Reconnecting" else "Connecting") to (link.reason ?: "Checking this device and your access")
            is Link.On -> "Connected" to link.network
        }
        val colour by animateColorAsState(
            when (link) {
                is Link.Off -> colors.onSurfaceVariant
                is Link.Connecting -> colors.secondary
                is Link.On -> colors.tertiary
            }, label = "state",
        )
        Surface(
            onClick = actions.toggle,
            modifier = Modifier.size(168.dp).semantics {
                contentDescription = if (link is Link.Off) "Connect" else "Disconnect"
            },
            shape = CircleShape, color = colour.copy(alpha = 0.14f),
        ) {
            Box(contentAlignment = Alignment.Center) {
                if (link is Link.Connecting) CircularProgressIndicator(Modifier.fillMaxSize(), color = colour, strokeWidth = 4.dp)
                Shield(colour, 72)
            }
        }
        Spacer(Modifier.height(20.dp))
        Column(Modifier.semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite }, horizontalAlignment = Alignment.CenterHorizontally) {
            Text(title, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.SemiBold)
            Muted(detail, center = true)
        }
        Spacer(Modifier.height(20.dp))
        Primary(if (link is Link.Off) "Connect" else if (link is Link.On) "Disconnect" else "Cancel", false, true, actions.toggle)
        Spacer(Modifier.height(12.dp))
        Problem(ui, model)

        if (link is Link.On) Card {
            Row2("Address", link.address.substringBefore('/'))
            Row2("Connected for", elapsed(link.since))
            val context = LocalContext.current
            Row2("Received", Formatter.formatShortFileSize(context, link.received))
            Row2("Sent", Formatter.formatShortFileSize(context, link.sent))
        }
        if (ui.networks.size > 1) Card("Network") {
            ui.networks.forEach { network ->
                Row(
                    Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable(role = Role.RadioButton) { model.choose(network) },
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    RadioButton(network.id == ui.network?.id, onClick = null)
                    Text(network.name, Modifier.padding(start = 12.dp))
                }
            }
        }
        ui.posture.filter { it.result == "fail" }.takeIf { it.isNotEmpty() }?.let { failing ->
            Card("This device needs attention") { failing.forEach { Text(it.detail ?: it.name) } }
        }
    }
}

@Composable
private fun SettingsPage(ui: Ui, model: Model, actions: Actions, modifier: Modifier, back: () -> Unit) {
    Column(modifier.verticalScroll(rememberScrollState()).padding(horizontal = 20.dp, vertical = 8.dp)) {
        TopBar("Settings", back)
        Card("Account") {
            Row2("Signed in as", ui.email.orEmpty())
            Row2("VPN address", ui.controlPlane?.let(Http::host).orEmpty())
            TextButton({ back(); model.signOut() }) { Text("Sign out", color = MaterialTheme.colorScheme.error) }
        }
        Card("Always-on VPN") {
            Muted("In Android's VPN settings, turn on “Always-on VPN” to connect whenever this device is on. Leave “Block connections without VPN” off: it also stops VPN10x from reaching your organisation.")
            OutlinedButton(actions.vpnSettings) { Text("Open VPN settings") }
        }
        Card("What your organisation can see about this device") {
            ui.posture.forEach { signal ->
                val name = when (signal.name) {
                    "os_version" -> "Android version"
                    "agent_version" -> "App version"
                    else -> signal.name.replace('_', ' ').replaceFirstChar(Char::uppercase)
                }
                Column(Modifier.padding(vertical = 4.dp)) {
                    Text(name, fontWeight = FontWeight.Medium, color = if (signal.result == "fail") MaterialTheme.colorScheme.error else Color.Unspecified)
                    Muted(signal.detail ?: signal.result)
                }
            }
        }
        Muted("VPN10x ${BuildConfig.VERSION_NAME}. Uses WireGuard, a registered trademark of Jason A. Donenfeld.")
        Spacer(Modifier.height(16.dp))
    }
}

@Composable
private fun Assistant(ui: Ui, model: Model, modifier: Modifier, back: () -> Unit) {
    Column(modifier.padding(horizontal = 20.dp, vertical = 8.dp)) {
        TopBar("Assistant", back) { if (ui.chat.isNotEmpty()) TextButton(model::newConversation, enabled = !ui.busy) { Text("New") } }
        val list = rememberLazyListState()
        LaunchedEffect(ui.chat.size) { if (ui.chat.isNotEmpty()) list.animateScrollToItem(ui.chat.size - 1) }
        LazyColumn(Modifier.weight(1f).fillMaxWidth(), list, verticalArrangement = Arrangement.spacedBy(12.dp)) {
            if (ui.chat.isEmpty()) item {
                Muted("Ask who has access, or say what should change: “Give sam@example.com access to staging”. Nothing changes until you confirm it.")
            }
            items(ui.chat) { item ->
                when (item) {
                    is ChatItem.Mine -> Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                        Surface(shape = RoundedCornerShape(12.dp), color = MaterialTheme.colorScheme.primary) {
                            Text(item.text, Modifier.widthIn(max = 420.dp).padding(12.dp, 8.dp))
                        }
                    }
                    is ChatItem.Theirs -> Text(item.text)
                    is ChatItem.Card -> ProposalCard(item, model)
                }
            }
        }
        if (ui.busy) LinearProgressIndicator(Modifier.fillMaxWidth().padding(vertical = 8.dp))
        Problem(ui, model)
        var text by rememberSaveable { mutableStateOf("") }
        val send = { if (text.isNotBlank() && !ui.busy) { model.ask(text.trim()); text = "" } }
        Row(Modifier.padding(vertical = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(text, { text = it }, Modifier.weight(1f), label = { Text("Message") }, maxLines = 4)
            Button(send, enabled = text.isNotBlank() && !ui.busy) { Text("Send") }
        }
    }
}

@Composable
private fun ProposalCard(card: ChatItem.Card, model: Model) = Card {
    val proposal = card.proposal
    Text(proposal.summary, fontWeight = FontWeight.SemiBold)
    // In full, however many: nobody should confirm a number.
    proposal.change.lines.forEach { Text("• $it", style = MaterialTheme.typography.bodyMedium) }
    proposal.result?.forEach { outcome ->
        Text("${outcome.subject}: ${outcome.message}", color = if (outcome.ok) MaterialTheme.colorScheme.tertiary else MaterialTheme.colorScheme.error)
    }
    if (proposal.pending) {
        val destructive = proposal.change.kind in setOf("offboard", "disconnect", "revoke_device")
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(
                { model.decide(proposal, true) }, enabled = !card.busy,
                colors = if (destructive) ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error) else ButtonDefaults.buttonColors(),
            ) { Text("Confirm") }
            OutlinedButton({ model.decide(proposal, false) }, enabled = !card.busy) { Text("Reject") }
        }
    } else if (proposal.result == null) {
        Muted(if (proposal.status == "rejected") "Rejected. Nothing was changed." else proposal.status.replaceFirstChar(Char::uppercase))
    }
}

@Composable
private fun TopBar(title: String, back: () -> Unit, extra: @Composable () -> Unit = {}) {
    Row(Modifier.fillMaxWidth().padding(bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        TextButton(back) { Text("Back") }
        Text(title, Modifier.weight(1f).semantics { heading() }, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
        extra()
    }
}

@Composable
private fun Card(title: String? = null, content: @Composable ColumnScope.() -> Unit) {
    Surface(Modifier.fillMaxWidth().padding(vertical = 6.dp), shape = RoundedCornerShape(16.dp), color = MaterialTheme.colorScheme.surface) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            title?.let { Text(it, Modifier.semantics { heading() }, fontWeight = FontWeight.SemiBold) }
            content()
        }
    }
}

@Composable
private fun Row2(label: String, value: String) = Row(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}) {
    Text(label, Modifier.weight(1f), color = MaterialTheme.colorScheme.onSurfaceVariant)
    Text(value, textAlign = TextAlign.End)
}

@Composable
private fun Problem(ui: Ui, model: Model) {
    val text = ui.error ?: return
    Surface(
        Modifier.fillMaxWidth().padding(vertical = 4.dp).semantics { liveRegion = LiveRegionMode.Assertive },
        shape = RoundedCornerShape(12.dp), color = MaterialTheme.colorScheme.error.copy(alpha = 0.12f),
    ) {
        Row(Modifier.padding(start = 16.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(text, Modifier.weight(1f).padding(vertical = 12.dp), color = MaterialTheme.colorScheme.error)
            TextButton(model::dismissError) { Text("Dismiss") }
        }
    }
}

@Composable
private fun Primary(text: String, busy: Boolean, enabled: Boolean, onClick: () -> Unit) {
    Button(onClick, Modifier.fillMaxWidth().heightIn(min = 52.dp), enabled = enabled && !busy) {
        if (busy) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp) else Text(text)
    }
}

@Composable
private fun Field(
    value: String, onChange: (String) -> Unit, label: String, type: KeyboardType, fill: ContentType? = null,
    action: ImeAction = ImeAction.Go, onDone: () -> Unit = {},
) = OutlinedTextField(
    value, onChange,
    Modifier.fillMaxWidth().semantics { fill?.let { contentType = it } },
    label = { Text(label) }, singleLine = true,
    keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = type, imeAction = action),
    keyboardActions = KeyboardActions(onGo = { onDone() }),
    visualTransformation = if (type == KeyboardType.Password) PasswordVisualTransformation() else androidx.compose.ui.text.input.VisualTransformation.None,
)

@Composable
private fun Title(text: String) =
    Text(text, Modifier.semantics { heading() }, style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.SemiBold)

@Composable
private fun Muted(text: String, center: Boolean = false) = Text(
    text, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium,
    textAlign = if (center) TextAlign.Center else null,
)

@Composable
private fun Shield(colour: Color, size: Int) =
    Image(painterResource(R.drawable.ic_shield), null, Modifier.size(size.dp), colorFilter = ColorFilter.tint(colour))

@Composable
private fun elapsed(since: Long): String {
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(since) { while (true) { now = System.currentTimeMillis(); delay(1000) } }
    return DateUtils.formatElapsedTime((now - since) / 1000)
}

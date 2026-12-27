package io.vpn10x.zerotrust

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.browser.customtabs.CustomTabsIntent
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import io.vpn10x.zerotrust.ui.Actions
import io.vpn10x.zerotrust.ui.Screens

class MainActivity : ComponentActivity() {
    private val model get() = (application as Vpn10xApp).model

    private val consent = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        if (it.resultCode == RESULT_OK) model.connect() else model.consentRefused()
    }
    private val notifications = registerForActivityResult(ActivityResultContracts.RequestPermission()) { connect() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        if (savedInstanceState == null) handle(intent)
        val actions = Actions(
            toggle = { if (model.vpn.link.value is Link.Off) connectAskingFirst() else model.disconnect() },
            browserSignIn = ::openBrowser,
            vpnSettings = ::openVpnSettings,
        )
        setContent {
            val ui by model.ui.collectAsState()
            val link by model.vpn.link.collectAsState()
            Screens(ui, link, model, actions)
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }

    override fun onResume() {
        super.onResume()
        model.refresh()
    }

    private fun handle(intent: Intent) {
        val data = intent.data ?: return
        if (intent.action == Intent.ACTION_VIEW && data.scheme == "io.vpn10x.zerotrust") model.browserReturned(data)
    }

    /** Asked at the first connect, when it is clear what it is for. The answer changes nothing about connecting. */
    private fun connectAskingFirst() {
        if (Build.VERSION.SDK_INT >= 33 && !getPreferences(MODE_PRIVATE).getBoolean("asked", false)) {
            getPreferences(MODE_PRIVATE).edit().putBoolean("asked", true).apply()
            notifications.launch(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            connect()
        }
    }

    private fun connect() {
        model.vpn.consentNeeded()?.let(consent::launch) ?: model.connect()
    }

    /** The browser, not a web view: this app must not be able to see what is typed there. */
    private fun openBrowser() {
        val url: Uri = model.browserSignIn()
        try {
            CustomTabsIntent.Builder().setEphemeralBrowsingEnabled(true).build().launchUrl(this, url)
        } catch (_: ActivityNotFoundException) {
            model.noBrowser()
        }
    }

    private fun openVpnSettings() {
        try {
            startActivity(Intent(Settings.ACTION_VPN_SETTINGS))
        } catch (_: ActivityNotFoundException) {
            startActivity(Intent(Settings.ACTION_SETTINGS))
        }
    }
}

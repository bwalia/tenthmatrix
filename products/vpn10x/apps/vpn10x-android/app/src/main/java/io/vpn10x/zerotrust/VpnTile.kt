package io.vpn10x.zerotrust

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.Intent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService

/** The switch in quick settings. */
class VpnTile : TileService() {
    private val model get() = (application as Vpn10xApp).model

    override fun onStartListening() = show()

    private fun show() {
        val tile = qsTile ?: return
        val link = model.vpn.link.value
        tile.state = if (link is Link.Off) Tile.STATE_INACTIVE else Tile.STATE_ACTIVE
        if (Build.VERSION.SDK_INT >= 29) {
            tile.subtitle = when (link) {
                is Link.Off -> null
                is Link.Connecting -> getString(R.string.connecting)
                is Link.On -> link.network
            }
        }
        tile.updateTile()
    }

    override fun onClick() {
        when {
            model.vpn.link.value !is Link.Off -> model.disconnect()
            // Turning protection on is harmless from a locked phone; turning it
            // off is not, and Android asks for the lock before either when set.
            model.ui.value.signedIn && model.vpn.consentNeeded() == null -> model.connect()
            else -> open()
        }
        show()
    }

    @SuppressLint("StartActivityAndCollapseDeprecated")
    private fun open() {
        val intent = Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (Build.VERSION.SDK_INT >= 34) {
            startActivityAndCollapse(PendingIntent.getActivity(this, 0, intent, PendingIntent.FLAG_IMMUTABLE))
        } else {
            @Suppress("DEPRECATION")
            startActivityAndCollapse(intent)
        }
    }
}

package dev.manis.app

import android.content.Intent
import android.net.VpnService
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import dev.manis.app.core.ManisServiceClient

/**
 * Native Android Quick Settings Tile for one-tap VPN control from the notification shade.
 */
class ManisTileService : TileService() {

    override fun onStartListening() {
        super.onStartListening()
        ManisServiceClient.ensureInitialized(this)
        refreshTile()
    }

    override fun onClick() {
        super.onClick()
        ManisServiceClient.ensureInitialized(this)
        if (ManisVpnService.active) {
            startService(
                Intent(this, ManisVpnService::class.java).setAction(ManisVpnService.ACTION_STOP),
            )
            updateTileState(active = false)
            return
        }

        val prepare = VpnService.prepare(this)
        if (prepare != null) {
            val launch = Intent(this, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                val pending = android.app.PendingIntent.getActivity(
                    this,
                    0,
                    launch,
                    android.app.PendingIntent.FLAG_UPDATE_CURRENT or android.app.PendingIntent.FLAG_IMMUTABLE,
                )
                startActivityAndCollapse(pending)
            } else {
                @Suppress("DEPRECATION")
                startActivityAndCollapse(launch)
            }
            return
        }

        startForegroundService(
            Intent(this, ManisVpnService::class.java).setAction(ManisVpnService.ACTION_START),
        )
        updateTileState(active = true)
    }

    private fun refreshTile() {
        updateTileState(active = ManisVpnService.active)
    }

    private fun updateTileState(active: Boolean) {
        val tile = qsTile ?: return
        val mode = when (ManisServiceClient.snapshot.value.status.routingMode) {
            "global" -> "Global"
            "direct" -> "Direct"
            else -> "Rule"
        }
        tile.label = "Manis"
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            tile.subtitle = if (active) mode else "Off"
        }
        tile.state = if (active) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        tile.updateTile()
    }
}

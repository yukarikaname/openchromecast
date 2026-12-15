package io.github.yukarikaname.openchromecast

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log
import androidx.core.content.ContextCompat

/** Start only the network receiver at boot; playback begins when a sender actually casts something. */
class BootReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    if (intent.action != Intent.ACTION_BOOT_COMPLETED) return
    if (!ReceiverPreferences(context).startWithOs) return
    try {
      ContextCompat.startForegroundService(context, Intent(context, ReceiverService::class.java))
    } catch (error: RuntimeException) {
      // A manufacturer can still impose a background-start restriction beyond the platform's boot exemption.
      Log.e(Tag, "Cannot start the receiver at boot", error)
    }
  }

  private companion object {
    const val Tag = "OpenChromecast"
  }
}

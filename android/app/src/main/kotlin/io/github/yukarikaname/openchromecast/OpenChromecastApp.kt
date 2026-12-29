package io.github.yukarikaname.openchromecast

import android.app.Application
import android.os.Build

/**
 * The process's player. A cast outlives the window, so the player cannot belong to the Activity, and it has
 * to outlive the service too: a service that stops is a cast that ended, not a player that is gone.
 */
class OpenChromecastApp : Application() {
  override fun onCreate() {
    super.onCreate()
    AppLog.init(this)
    AppLog.i(
      "OpenChromecast",
      "OpenCast Receiver ${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE}) on Android " +
        "${Build.VERSION.RELEASE} (SDK ${Build.VERSION.SDK_INT}), ${Build.MODEL}",
    )
    // Loaded here and not by the service: the player is a process-wide object now, its first status report
    // happens while the Application is being built, and a report before the library exists is a crash.
    System.loadLibrary("openchromecast")
  }

  val player: ReceiverPlayer by lazy { ReceiverPlayer(this) }
}

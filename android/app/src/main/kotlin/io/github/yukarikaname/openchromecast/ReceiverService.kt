package io.github.yukarikaname.openchromecast

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import androidx.core.app.ServiceCompat
import androidx.media3.session.MediaSession
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/**
 * The receiver as a service, because a cast outlives the window that showed it: the Activity may be
 * resized, recreated by a fold, or closed, and the TLS service and its player keep running.
 *
 * The protocol itself is Rust - `libopenchromecast.so` is the same crate the desktop binary runs - so this
 * class owns a lifetime, a notification and the media session that hands the player to the system.
 *
 * The notification is not a keep-alive trick: Android requires a foreground service to show one, and an app
 * that hides it is killed rather than trusted. It carries the title instead of a fixed line, which is what a
 * person looking at their TV wants from it.
 */
class ReceiverService : Service() {
  private var running = false
  private var mediaSession: MediaSession? = null
  private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
  /** Held while the receiver advertises: Android drops multicast for an app that has not asked. */
  private var multicast: WifiManager.MulticastLock? = null

  private val player: ReceiverPlayer
    get() = (application as OpenChromecastApp).player

  override fun onCreate() {
    super.onCreate()
    // The system's controls: media keys and the lock screen read the session, not the window.
    mediaSession = MediaSession.Builder(this, player.exoPlayer).build()
    val channel = NotificationChannel(Channel, "Receiver", NotificationManager.IMPORTANCE_LOW)
    getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
    scope.launch { player.nowPlaying.collect { update(it) } }
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (intent?.action == ActionToggle) {
      // The media control's button: the same command a sender's pause/play would send.
      player.toggle()
      return START_STICKY
    }
    // mDNS is multicast, and without the lock the advertisement leaves and nothing answers: a device that
    // is not on a picker is a receiver that does not exist. A network without Wi-Fi (an emulator on
    // ethernet, a TV on a cable) has no lock to take, and the receiver is still worth running.
    multicast =
      applicationContext
        .getSystemService(WifiManager::class.java)
        ?.createMulticastLock("openchromecast")
        ?.apply {
          setReferenceCounted(false)
          acquire()
        }

    running = nativeStart(Port, "${Build.MODEL} (${getString(R.string.app_name)})", player)
    startForeground(NotificationId, notification(player.nowPlaying.value))
    return START_STICKY
  }

  /** A report from the player: the notification follows it. */
  private fun update(now: ReceiverPlayer.NowPlaying?) {
    if (!running) return
    getSystemService(NotificationManager::class.java).notify(NotificationId, notification(now))
  }

  private fun notification(now: ReceiverPlayer.NowPlaying?): Notification {
    val playing = now?.state == "PLAYING"
    val toggle =
      PendingIntent.getService(
        this,
        0,
        Intent(this, ReceiverService::class.java).setAction(ActionToggle),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
      )
    // MediaStyle plus the session token is what makes the shade and the lock screen treat this as a media
    // notification, with the system's own transport controls, instead of a plain message.
    val style =
      Notification.MediaStyle()
        .setMediaSession(mediaSession?.platformToken)
        .setShowActionsInCompactView(0)
    val line =
      when {
        now?.title == null -> "Advertising on the network, port $Port"
        now.state == "PAUSED" -> "Paused: ${now.title}"
        now.state == "BUFFERING" -> "Loading: ${now.title}"
        now.state == "PLAYING" -> "Playing: ${now.title}"
        else -> now.title
      }
    return Notification.Builder(this, Channel)
      .setContentTitle(getString(R.string.app_name))
      .setContentText(line)
      .setSmallIcon(android.R.drawable.stat_sys_upload_done)
      .setOngoing(true)
      .setStyle(style)
      .addAction(
        if (playing) android.R.drawable.ic_media_pause else android.R.drawable.ic_media_play,
        if (playing) "Pause" else "Play",
        toggle,
      )
      .build()
  }

  override fun onDestroy() {
    if (running) nativeStop()
    running = false
    player.stop()
    mediaSession?.release()
    mediaSession = null
    scope.cancel()
    multicast?.release()
    multicast = null
    super.onDestroy()
  }

  override fun onBind(intent: Intent?): IBinder? = null

  private companion object {
    const val Channel = "receiver"
    const val NotificationId = 1
    const val Port = 8009
    const val ActionToggle = "io.github.yukarikaname.openchromecast.TOGGLE"

    /** Start the receiver; true when it is up (idempotent, the system may start us twice). */
    @JvmStatic private external fun nativeStart(port: Int, name: String, player: Any): Boolean

    /** Stop it and wait for its thread. */
    @JvmStatic private external fun nativeStop(): Boolean
  }
}

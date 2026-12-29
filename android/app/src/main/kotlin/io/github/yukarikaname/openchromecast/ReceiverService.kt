package io.github.yukarikaname.openchromecast

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.IBinder
import android.os.PowerManager
import android.provider.Settings
import androidx.core.app.ServiceCompat
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.MediaSession
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.distinctUntilChangedBy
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
    scope.launch {
      // The session redraws its own progress; only a real notification change needs a notification post.
      player.nowPlaying
        .distinctUntilChangedBy { listOf(it?.title, it?.state, it?.duration, it?.error) }
        .collect { update(it) }
    }
    scope.launch {
      player.video.collect { video ->
        if (video) {
          wakeScreen()
          showWindow()
        }
      }
    }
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

    val preferences = ReceiverPreferences(application)
    running =
      nativeStart(
        Port,
        preferences.receiverName(),
        preferences.deviceId,
        player,
        AppLog.file.absolutePath,
        BuildConfig.DEBUG,
      )
    runningState.value = running
    // Android 15 forbids launching a mediaPlayback service from BOOT_COMPLETED. Advertising is a
    // connectedDevice service; update() adds mediaPlayback only when a sender supplies media.
    ServiceCompat.startForeground(
      this,
      NotificationId,
      notification(player.nowPlaying.value),
      ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE,
    )
    return START_STICKY
  }

  /**
   * Turn the screen on for a cast with a picture, under the same permission as opening the window. The
   * window keeps it on from there, so this only has to last until the window is up. The flags are
   * deprecated in favour of setTurnScreenOn, which a window that was already open does not always honour.
   */
  @Suppress("DEPRECATION")
  private fun wakeScreen() {
    val power = getSystemService(PowerManager::class.java)
    if (!running || power.isInteractive || !Settings.canDrawOverlays(this)) return
    power
      .newWakeLock(
        PowerManager.SCREEN_BRIGHT_WAKE_LOCK or PowerManager.ACQUIRE_CAUSES_WAKEUP,
        "openchromecast:cast",
      )
      .acquire(WakeMs)
  }

  /**
   * Bring the window up for a cast with a picture. Android lets a background app do this only when its
   * owner has allowed it to appear on top, so without that the notification is the way in.
   */
  private fun showWindow() {
    if (!running || MainActivity.visible || !Settings.canDrawOverlays(this)) return
    try {
      startActivity(
        Intent(this, MainActivity::class.java)
          .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
          .putExtra(MainActivity.ForCast, true)
      )
    } catch (error: RuntimeException) {
      AppLog.w("OpenChromecast", "cannot open the window for a cast", error)
    }
  }

  /** A report from the player: the notification follows it. */
  private fun update(now: ReceiverPlayer.NowPlaying?) {
    if (!running) return
    val hasMedia = now != null && now.state != "IDLE" && now.state != "ENDED"
    if (hasMedia) {
      val type =
        ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE or
          ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK
      ServiceCompat.startForeground(this, NotificationId, notification(now), type)
    } else {
      // Types accumulate until the service stops; a later startForeground cannot remove mediaPlayback.
      getSystemService(NotificationManager::class.java).notify(NotificationId, notification(now))
    }
  }

  @androidx.annotation.OptIn(markerClass = [UnstableApi::class])
  private fun notification(now: ReceiverPlayer.NowPlaying?): Notification {
    // A camera is cast without a title.
    val name = now?.title ?: "untitled stream"
    val line =
      when {
        now?.error != null -> now.error
        now == null || now.state == "IDLE" -> "Advertising on the network, port $Port"
        now.state == "PAUSED" -> "Paused: $name"
        now.state == "BUFFERING" -> "Loading: $name"
        now.state == "PLAYING" -> "Playing: $name"
        now.state == "ENDED" -> "Finished: $name"
        else -> name
      }
    val builder =
      Notification.Builder(this, Channel)
        .setContentTitle(getString(R.string.app_name))
        .setContentText(line)
        .setSmallIcon(android.R.drawable.stat_sys_upload_done)
        .setOngoing(true)
        .setContentIntent(
          PendingIntent.getActivity(
            this,
            1,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
          )
        )
    val hasMedia = now != null && now.state != "IDLE" && now.state != "ENDED"
    if (hasMedia) {
      val playing = now.state == "PLAYING"
      val toggle =
        PendingIntent.getService(
          this,
          0,
          Intent(this, ReceiverService::class.java).setAction(ActionToggle),
          PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
      // MediaStyle plus the session token gives an active cast the system's transport controls and seek bar.
      builder
        .setStyle(
          Notification.MediaStyle()
            .setMediaSession(mediaSession?.platformToken)
            .setShowActionsInCompactView(0)
        )
        .addAction(
          if (playing) android.R.drawable.ic_media_pause else android.R.drawable.ic_media_play,
          if (playing) "Pause" else "Play",
          toggle,
        )
    }
    return builder.build()
  }

  override fun onDestroy() {
    if (running) nativeStop()
    running = false
    runningState.value = false
    player.stop()
    mediaSession?.release()
    mediaSession = null
    scope.cancel()
    multicast?.release()
    multicast = null
    super.onDestroy()
  }

  override fun onBind(intent: Intent?): IBinder? = null

  companion object {
    /** What an Activity observes after BOOT_COMPLETED started the service without it. */
    private val runningState = MutableStateFlow(false)
    val active: StateFlow<Boolean> = runningState.asStateFlow()

    private const val Channel = "receiver"
    private const val NotificationId = 1
    private const val WakeMs = 10_000L
    private const val Port = 8009
    private const val ActionToggle = "io.github.yukarikaname.openchromecast.TOGGLE"

    /** Start the receiver; true when it is up (idempotent, the system may start us twice). */
    @JvmStatic
    private external fun nativeStart(
      port: Int,
      name: String,
      deviceId: String,
      player: Any,
      logPath: String,
      verbose: Boolean,
    ): Boolean

    /** Stop it and wait for its thread. */
    @JvmStatic private external fun nativeStop(): Boolean
  }
}

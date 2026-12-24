package io.github.yukarikaname.openchromecast

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.Timeline
import androidx.media3.common.Tracks
import androidx.media3.common.util.UnstableApi
import androidx.media3.common.util.Util
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.HttpDataSource
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.hls.HlsManifest
import androidx.media3.exoplayer.hls.HlsMediaSource
import androidx.media3.exoplayer.hls.playlist.HlsMediaPlaylist
import androidx.media3.ui.PlayerView
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import org.json.JSONObject

/**
 * The Android half of the player: ExoPlayer, driven by the receiver's command channel through JNI.
 *
 * Every command comes from the Rust side and every report goes back there - a cast's state is the
 * sender's, and this class is the thing that knows what ExoPlayer is actually doing. The same report is
 * what the window and the notification show, so there is one copy of "what is playing".
 *
 * ExoPlayer only answers on the thread that built it, and the receiver's commands arrive on a JNI thread
 * that is not this one, so every entry point hops to the main thread first.
 */
@androidx.annotation.OptIn(markerClass = [UnstableApi::class])
class ReceiverPlayer(private val context: Context) {
  /** What the window and the notification say. */
  data class NowPlaying(
    val title: String?,
    val state: String,
    val position: Float,
    val duration: Float,
    /** Why the last cast is not playing, for the person in front of the screen. */
    val error: String? = null,
    /** What the stream holds, so a cast without a picture explains itself. */
    val details: String? = null,
  )

  private val main = Handler(Looper.getMainLooper())
  // A cast is played with the screen off, which is the point of a receiver: keep the CPU and the network
  // awake for as long as there is something to play, and let the foreground service keep the process.
  private val player: ExoPlayer =
    ExoPlayer.Builder(
        context,
        // A tablet's first decoder may refuse a camera's size or profile that its next one takes.
        DefaultRenderersFactory(context).setEnableDecoderFallback(true),
      )
      .build()
      .apply { setWakeMode(C.WAKE_MODE_NETWORK) }
  private val hasVideo = MutableStateFlow(false)
  private val now = MutableStateFlow<NowPlaying?>(null)
  private var title: String? = null
  private var lastLogged: String? = null
  // A stream the player refused before it could raise a playback error of its own.
  private var loadError: String? = null
  private var details: String? = null
  private var streaming = false
  private var retries = 0
  // Waiting to try a stream again. The cast goes on as far as a sender and the window are concerned.
  private var reconnecting = false
  // Reconnected, and not yet sure that the server has anything newer than what was already shown.
  private var checking = false
  private var shownUpTo: Long? = null
  private var view: PlayerView? = null
  // A live stream's own position is a place in a window that moves along with it, so it stands still. What a
  // sender shows is how long the cast has been playing.
  private var live = false
  private var playedMs = 0L
  private var playingSince: Long? = null
  private val reconnect =
    object : Runnable {
      override fun run() {
        reconnecting = false
        checking = true
        // A live stream's old position is what the server no longer has; anything else resumes in place.
        if (player.isCurrentMediaItemLive) player.seekToDefaultPosition()
        player.prepare()
      }
    }
  private val progressReporter =
    object : Runnable {
      override fun run() = report()
    }

  /** Whether the window should show a picture rather than the status cards. */
  val video: StateFlow<Boolean> = hasVideo

  /** What is playing, for the window and for the notification. */
  val nowPlaying: StateFlow<NowPlaying?> = now

  /** The player itself, for the media session that gives it to the system. */
  val exoPlayer: ExoPlayer get() = player

  private fun onMain(block: () -> Unit) {
    if (Looper.myLooper() == Looper.getMainLooper()) block() else main.post(block)
  }

  /** LOAD: the JSON carries url, position, autoplay, video, title and cover. */
  fun load(spec: String) =
    onMain {
      Log.i(Tag, "load $spec")
      val json = JSONObject(spec)
      title = if (json.isNull("title")) null else json.optString("title").ifEmpty { null }
      details = null
      streaming = false
      live = false
      playedMs = 0
      playingSince = null
      cancelReconnect()
      val item =
        MediaItem.Builder()
          .setUri(json.getString("url"))
          .setMediaMetadata(MediaMetadata.Builder().setTitle(title).build())
          .build()
      loadError = null
      try {
        val source = item.localConfiguration
        if (source != null && Util.inferContentType(source.uri) == C.CONTENT_TYPE_HLS) {
          streaming = true
          // Look inside the stream for its tracks instead of trusting the playlist's CODECS line, which
          // leaves the picture out when it is missing or names the video in a way ExoPlayer does not know.
          player.setMediaSource(
            HlsMediaSource.Factory(DefaultDataSource.Factory(context))
              .setAllowChunklessPreparation(false)
              .createMediaSource(item)
          )
        } else {
          player.setMediaItem(item)
        }
        // Only seek when asked to: a live stream starts at its live edge, and zero is its oldest segment.
        val position = (json.optDouble("position", 0.0) * 1000).toLong()
        if (position > 0) player.seekTo(position)
        player.prepare()
        player.playWhenReady = json.optBoolean("autoplay", true)
        hasVideo.value = json.optBoolean("video", false)
      } catch (error: RuntimeException) {
        // ExoPlayer throws here for a format it has no module for. This is the main thread, so letting it
        // go would take the receiver down with the cast; the sender gets a failed load instead.
        Log.e(Tag, "cannot load", error)
        loadError = "This stream format is not supported"
        player.stop()
        player.clearMediaItems()
        hasVideo.value = false
      }
      report()
    }

  fun play() = onMain { player.play() }

  /** What a media control's play/pause button asks for. */
  fun toggle() = onMain { if (player.isPlaying) player.pause() else player.play() }

  fun pause() = onMain { player.pause() }

  fun seek(position: Float) = onMain { player.seekTo((position * 1000).toLong()) }

  fun stop() =
    onMain {
      loadError = null
      cancelReconnect()
      player.stop()
      player.clearMediaItems()
      hasVideo.value = false
      title = null
      report()
    }

  fun setVolume(level: Float) = onMain { player.volume = level.coerceIn(0f, 1f) }

  fun setMute(muted: Boolean) = onMain { player.volume = if (muted) 0f else 1f }

  /** Paint the player into a view: the surface is the window's, the player is the process's. */
  fun bind(view: PlayerView) =
    onMain {
      view.useController = false
      view.player = player
      this.view = view
    }

  fun unbind(view: PlayerView) = 
    onMain {
      if (view.player === player) view.player = null
      if (this.view === view) this.view = null
    }

  fun release() =
    onMain {
      main.removeCallbacks(progressReporter)
      cancelReconnect()
      player.release()
    }

  private val listener =
    object : Player.Listener {
      override fun onPlaybackStateChanged(playbackState: Int) = report()

      // Media that plays, not merely a prepared stream, is what ends a run of failures.
      override fun onIsPlayingChanged(isPlaying: Boolean) {
        if (isPlaying && !checking) retries = 0
        val time = SystemClock.elapsedRealtime()
        playingSince?.let { playedMs += time - it }
        playingSince = if (isPlaying) time else null
        report()
      }

      // A camera that stopped leaves its last seconds on the server, and playing those again and again looks
      // like a picture. After a reconnect only a playlist that has moved on counts as the stream being back.
      override fun onTimelineChanged(timeline: Timeline, reason: Int) {
        if (!checking) return
        val playlist = (player.currentManifest as? HlsManifest)?.mediaPlaylist ?: return
        if (playlist.hasEndTag || endOf(playlist) != shownUpTo) {
          checking = false
          return
        }
        player.stop()
        if (!reconnectLater("nothing new from the camera")) {
          loadError = "The camera has stopped sending new video"
          hasVideo.value = false
        }
        report()
      }

      // The stream itself says whether there is a picture. The sender's content type does not: HLS, which is
      // how Home Assistant casts a camera, is an application/ type whatever it carries.
      override fun onTracksChanged(tracks: Tracks) {
        if (tracks.isEmpty) return
        val shown = tracks.isTypeSelected(C.TRACK_TYPE_VIDEO)
        val video =
          tracks.groups.firstOrNull { it.type == C.TRACK_TYPE_VIDEO }?.getTrackFormat(0)?.let {
            "${it.sampleMimeType} ${it.width}x${it.height} ${it.codecs.orEmpty()}".trim()
          }
        details =
          when {
            video == null -> "Sound only: this stream has no video"
            !shown -> "This device cannot show this video: $video"
            else -> video
          }
        Log.i(Tag, "tracks: $details")
        hasVideo.value = shown
        report()
      }

      override fun onEvents(player: Player, events: Player.Events) = report()

      override fun onPlayerError(error: PlaybackException) {
        Log.e(Tag, "playback error", error)
        // A camera's server keeps only its last few seconds, so one network hiccup is enough to ask for a
        // segment that is gone. The stream itself is still there: go back to it at its live edge.
        if (streaming && isRecoverable(error)) {
          // Left alone when the server could not be asked: the last answer is still the one to compare with.
          (player.currentManifest as? HlsManifest)?.mediaPlaylist?.let { shownUpTo = endOf(it) }
          reconnectLater(describe(error))
        }
        report()
      }
    }

  init {
    // Attached once both the player and the listener exist; the listener reports into `report`, which
    // reads the player, so it cannot be attached from the player's own initializer.
    player.addListener(listener)
  }

  private fun endOf(playlist: HlsMediaPlaylist) = playlist.mediaSequence + playlist.segments.size

  /** False when it has been tried often enough. */
  private fun reconnectLater(why: String): Boolean {
    checking = false
    if (retries >= RetryDelaysMs.size) return false
    reconnecting = true
    main.postDelayed(reconnect, RetryDelaysMs[retries++])
    Log.i(Tag, "reconnecting, attempt $retries: $why")
    return true
  }

  private fun cancelReconnect() {
    main.removeCallbacks(reconnect)
    checking = false
    shownUpTo = null
    reconnecting = false
    retries = 0
  }

  private fun isRecoverable(error: PlaybackException) =
    when (error.errorCode) {
      PlaybackException.ERROR_CODE_BEHIND_LIVE_WINDOW,
      PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS,
      PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED,
      PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_TIMEOUT,
      PlaybackException.ERROR_CODE_IO_UNSPECIFIED -> true
      else -> false
    }

  /** The error for a person: which answer, to which file. Never the address, which can carry a token. */
  private fun describe(error: PlaybackException): String {
    val refused =
      generateSequence<Throwable>(error) { it.cause }
        .filterIsInstance<HttpDataSource.InvalidResponseCodeException>()
        .firstOrNull() ?: return error.errorCodeName
    return "the server answered ${refused.responseCode} for ${refused.dataSpec.uri.lastPathSegment}"
  }

  /** The whole status, because a sender reads one and the receiver keeps one. */
  private fun report() {
    val failure = if (reconnecting) null else player.playerError
    val state =
      when (player.playbackState) {
        Player.STATE_IDLE -> if (reconnecting) "BUFFERING" else "IDLE"
        Player.STATE_BUFFERING -> "BUFFERING"
        Player.STATE_READY -> if (player.isPlaying) "PLAYING" else "PAUSED"
        Player.STATE_ENDED -> "ENDED"
        else -> "IDLE"
      }
    if (state != lastLogged) {
      Log.i(Tag, "status $state")
      lastLogged = state
    }
    // A fresh load is IDLE for a moment; only an ending or a failure puts the cards back.
    if (failure != null || state == "ENDED") {
      hasVideo.value = false
    }
    live = live || player.isCurrentMediaItemLive
    val position =
      if (live) playedMs + (playingSince?.let { SystemClock.elapsedRealtime() - it } ?: 0)
      else player.currentPosition
    // More than a hiccup: say so on the picture, which would otherwise just stand still or go black.
    view?.setCustomErrorMessage(if (streaming && retries > 1) "Waiting for the camera\u2026" else null)
    val current =
      NowPlaying(
        title = title,
        state = state,
        position = position / 1000f,
        duration = if (!live && player.duration > 0) player.duration / 1000f else 0f,
        error = loadError ?: failure?.let { "Cannot play: ${describe(it)}" },
        details = details,
      )
    now.value = current
    val json =
      JSONObject()
        .put("state", state)
        .put("position", current.position.toDouble())
        .put("duration", current.duration.toDouble())
        .put("volume", player.volume.toDouble())
        .put("muted", player.volume == 0f)
        .put("error", (loadError ?: failure) != null)
    nativeStatus(json.toString())
    // Cast senders estimate between status packets, but Android otherwise reports a new position only
    // when the player changes state. One packet a second also resynchronises their estimated seek bar.
    main.removeCallbacks(progressReporter)
    if (player.isPlaying) main.postDelayed(progressReporter, ProgressIntervalMs)
  }

  private companion object {
    const val Tag = "OpenChromecast"
    const val ProgressIntervalMs = 1000L
    /**
     * Over a minute in all, for a camera that restarts. Never more than half a minute apart: a Home
     * Assistant stream nobody asks for in that time expires.
     */
    val RetryDelaysMs = longArrayOf(500, 1000, 2000, 4000, 8000, 15000, 15000, 15000, 15000)
    @JvmStatic external fun nativeStatus(status: String)
  }
}

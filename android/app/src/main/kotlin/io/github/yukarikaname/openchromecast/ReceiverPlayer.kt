package io.github.yukarikaname.openchromecast

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.common.Tracks
import androidx.media3.common.util.UnstableApi
import androidx.media3.common.util.Util
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.hls.HlsMediaSource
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
      val item =
        MediaItem.Builder()
          .setUri(json.getString("url"))
          .setMediaMetadata(MediaMetadata.Builder().setTitle(title).build())
          .build()
      loadError = null
      try {
        val source = item.localConfiguration
        if (source != null && Util.inferContentType(source.uri) == C.CONTENT_TYPE_HLS) {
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
    }

  fun unbind(view: PlayerView) = onMain { if (view.player === player) view.player = null }

  fun release() =
    onMain {
      main.removeCallbacks(progressReporter)
      player.release()
    }

  private val listener =
    object : Player.Listener {
      override fun onPlaybackStateChanged(playbackState: Int) = report()

      override fun onIsPlayingChanged(isPlaying: Boolean) = report()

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

      override fun onPlayerError(error: androidx.media3.common.PlaybackException) {
        Log.e(Tag, "playback error", error)
        report()
      }
    }

  init {
    // Attached once both the player and the listener exist; the listener reports into `report`, which
    // reads the player, so it cannot be attached from the player's own initializer.
    player.addListener(listener)
  }

  /** The whole status, because a sender reads one and the receiver keeps one. */
  private fun report() {
    val state =
      when (player.playbackState) {
        Player.STATE_IDLE -> "IDLE"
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
    if (player.playerError != null || state == "ENDED") {
      hasVideo.value = false
    }
    val current =
      NowPlaying(
        title = title,
        state = state,
        position = player.currentPosition / 1000f,
        duration = if (player.duration > 0) player.duration / 1000f else 0f,
        error = loadError ?: player.playerError?.let { "Cannot play: ${it.errorCodeName}" },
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
        .put("error", (loadError ?: player.playerError) != null)
    nativeStatus(json.toString())
    // Cast senders estimate between status packets, but Android otherwise reports a new position only
    // when the player changes state. One packet a second also resynchronises their estimated seek bar.
    main.removeCallbacks(progressReporter)
    if (player.isPlaying) main.postDelayed(progressReporter, ProgressIntervalMs)
  }

  private companion object {
    const val Tag = "OpenChromecast"
    const val ProgressIntervalMs = 1000L
    @JvmStatic external fun nativeStatus(status: String)
  }
}

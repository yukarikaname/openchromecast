package io.github.yukarikaname.openchromecast.ui

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.ui.PlayerView
import io.github.yukarikaname.openchromecast.ReceiverPlayer

/** The picture: ExoPlayer's surface in a PlayerView, with no controller of its own - a receiver's controls
 * are the sender's. */
@Composable
fun PlayerSurface(player: ReceiverPlayer, modifier: Modifier = Modifier) {
  AndroidView(
    modifier = modifier,
    factory = { context ->
      PlayerView(context).apply {
        setBackgroundColor(android.graphics.Color.BLACK)
        useController = false
        keepScreenOn = true
        player.bind(this)
      }
    },
    onRelease = { view -> player.unbind(view) },
  )
}

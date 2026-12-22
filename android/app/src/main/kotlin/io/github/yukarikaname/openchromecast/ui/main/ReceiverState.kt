package io.github.yukarikaname.openchromecast.ui.main

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel

/** What the status window knows. The cast itself lives in the service; this is the part a window shows. */
data class ReceiverState(
  // Empty until the receiver says what it advertises: the name is the service's, and inventing one here
  // meant the window kept the name the app had before it was renamed.
  val deviceName: String = "",
  val port: Int = 8009,
  val running: Boolean = false,
  val startWithOs: Boolean = false,
  val openOnCast: Boolean = false,
  val cast: CastInfo? = null,
)

/** The media a sender last asked for, as the window names it. */
data class CastInfo(val title: String, val app: String? = null)

class ReceiverViewModel : ViewModel() {
  var state by mutableStateOf(ReceiverState())
    private set

  fun setRunning(running: Boolean) {
    state = state.copy(running = running, cast = if (running) state.cast else null)
  }

  fun setDeviceName(name: String) {
    state = state.copy(deviceName = name)
  }

  fun setStartWithOs(enabled: Boolean) {
    state = state.copy(startWithOs = enabled)
  }

  fun setOpenOnCast(enabled: Boolean) {
    state = state.copy(openOnCast = enabled)
  }

  fun setCast(cast: CastInfo?) {
    state = state.copy(cast = cast)
  }
}

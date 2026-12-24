package io.github.yukarikaname.openchromecast

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import io.github.yukarikaname.openchromecast.ui.PlayerSurface
import io.github.yukarikaname.openchromecast.ui.main.CastInfo
import io.github.yukarikaname.openchromecast.ui.main.ReceiverScreen
import io.github.yukarikaname.openchromecast.ui.main.ReceiverViewModel
import io.github.yukarikaname.openchromecast.ui.theme.OpenChromecastTheme
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
  private val receiver: ReceiverViewModel by viewModels()
  private val notifications =
    registerForActivityResult(ActivityResultContracts.RequestPermission()) {}
  /** Opened by a cast and not by a person, so the end of the cast gives the screen back. */
  private var openedForCast = false

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    if (savedInstanceState == null) openFor(intent)

    // The receiver's notification is the service's contract with the user; on 13+ it is also a permission
    // the app has to ask for, or the notification exists and nobody sees it.
    if (
      Build.VERSION.SDK_INT >= 33 &&
        checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
    ) {
      notifications.launch(Manifest.permission.POST_NOTIFICATIONS)
    }

    val app = application as OpenChromecastApp
    val preferences = ReceiverPreferences(application)
    receiver.setStartWithOs(preferences.startWithOs)
    receiver.setDeviceName(preferences.receiverName())
    // A television starts as a receiver: nobody picks up a remote to switch one on. `tv` is a debug extra so
    // the television layout can be tried on a phone emulator.
    val television =
      intent?.getBooleanExtra("tv", false) == true ||
        packageManager.hasSystemFeature(PackageManager.FEATURE_LEANBACK)
    if (television && !ReceiverService.active.value) {
      startForegroundService(Intent(this, ReceiverService::class.java))
    }
    enableEdgeToEdge()
    lifecycleScope.launch {
      app.player.video.collectLatest { video ->
        if (video) {
          // Said before the window is opened again: a window behind the lock screen is not started, so an
          // intent that carries the same wish would never reach it.
          if (Settings.canDrawOverlays(this@MainActivity)) overLockScreen(true)
          fillScreen(true)
        } else {
          // A sender that loads the next stream drops the picture for a moment; that is not the end.
          delay(CastEndMs)
          fillScreen(false)
          overLockScreen(false)
          if (openedForCast) {
            openedForCast = false
            moveTaskToBack(true)
          }
        }
      }
    }
    setContent {
      OpenChromecastTheme {
        val shown by app.player.nowPlaying.collectAsStateWithLifecycle()
        val running by ReceiverService.active.collectAsStateWithLifecycle()
        val current = shown
        val state =
          receiver.state.copy(
            running = running,
            cast =
              current
                ?.takeIf { running && (it.error != null || it.state != "IDLE") }
                ?.let { CastInfo(it.title ?: "Untitled stream", it.error ?: listOfNotNull(it.state, it.details).joinToString("\n")) },
          )
        val video by app.player.video.collectAsStateWithLifecycle()
        Surface(modifier = Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
          if (video) {
            // A cast is showing: the picture is the window, and the status cards are what it shows when
            // nothing is on.
            PlayerSurface(app.player, modifier = Modifier.fillMaxSize().background(Color.Black))
          } else {
            ReceiverScreen(
              state = state,
              isTelevision = television,
              onRunningChange = { running ->
                receiver.setRunning(running)
                val intent = Intent(this, ReceiverService::class.java)
                if (running) startForegroundService(intent) else stopService(intent)
              },
              onStartWithOsChange = { enabled ->
                receiver.setStartWithOs(enabled)
                preferences.startWithOs = enabled
              },
              onOpenOnCastChange = {
                // The system's own page: only the owner can grant or take back this one.
                startActivity(
                  Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:$packageName"))
                )
              },
              onDeviceNameChange = { name ->
                preferences.deviceName = name
                receiver.setDeviceName(preferences.receiverName())
                if (ReceiverService.active.value) {
                  val intent = Intent(this, ReceiverService::class.java)
                  stopService(intent)
                  startForegroundService(intent)
                }
              },
            )
          }
        }
      }
    }
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    openFor(intent)
  }

  override fun onStart() {
    super.onStart()
    visible = true
  }

  override fun onResume() {
    super.onResume()
    receiver.setOpenOnCast(Settings.canDrawOverlays(this))
  }

  override fun onStop() {
    visible = false
    super.onStop()
  }

  private fun openFor(intent: Intent?) {
    openedForCast = intent?.getBooleanExtra(ForCast, false) == true
    if (openedForCast) overLockScreen(true)
  }

  /** A cast wakes the screen it is for, and only for as long as it has a picture. */
  private fun overLockScreen(on: Boolean) {
    if (Build.VERSION.SDK_INT >= 27) {
      setShowWhenLocked(on)
      setTurnScreenOn(on)
    }
  }

  /** The picture and nothing else, on a screen that stays on until the cast ends. */
  private fun fillScreen(on: Boolean) {
    // On the window and not the picture's view, which comes and goes when a stream is loaded again.
    if (on) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    val bars = WindowCompat.getInsetsController(window, window.decorView)
    bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
    if (on) bars.hide(WindowInsetsCompat.Type.systemBars()) else bars.show(WindowInsetsCompat.Type.systemBars())
  }

  companion object {
    const val ForCast = "for_cast"
    private const val CastEndMs = 3000L

    /** Whether the window is on screen, for the service that would otherwise open it. */
    @Volatile
    var visible = false
      private set
  }
}

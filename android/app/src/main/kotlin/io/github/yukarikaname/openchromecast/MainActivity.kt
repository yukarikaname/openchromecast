package io.github.yukarikaname.openchromecast

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.yukarikaname.openchromecast.ui.PlayerSurface
import io.github.yukarikaname.openchromecast.ui.main.CastInfo
import io.github.yukarikaname.openchromecast.ui.main.ReceiverScreen
import io.github.yukarikaname.openchromecast.ui.main.ReceiverViewModel
import io.github.yukarikaname.openchromecast.ui.theme.OpenChromecastTheme

class MainActivity : ComponentActivity() {
  private val receiver: ReceiverViewModel by viewModels()
  private val notifications =
    registerForActivityResult(ActivityResultContracts.RequestPermission()) {}

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)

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
                ?.takeIf { running && (it.title != null || it.error != null) }
                ?.let { CastInfo(it.title ?: "Untitled stream", it.error ?: it.state) },
          )
        val video by app.player.video.collectAsStateWithLifecycle()
        Surface(modifier = Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
          if (video) {
            // A cast is showing: the picture is the window, and the status cards are what it shows when
            // nothing is on.
            PlayerSurface(app.player, modifier = Modifier.fillMaxSize())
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
}

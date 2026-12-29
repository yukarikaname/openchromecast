package io.github.yukarikaname.openchromecast.ui.main

import android.os.Build
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.togetherWith
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Card
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MotionScheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.tooling.preview.Devices
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.yukarikaname.openchromecast.AppLog
import io.github.yukarikaname.openchromecast.R
import io.github.yukarikaname.openchromecast.ui.theme.OpenChromecastTheme

/** The springs every state change here uses, from the expressive motion scheme. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
private val Motion = MotionScheme.expressive()

/** Width at which there is room for two panes. The Material compact/medium breakpoint. */
private val TwoPaneWidth = 600.dp

/**
 * The receiver's window. It is a status window, not a player: a cast is run by the foreground service, and
 * this is what a person sees while it runs - whether it is up, what is playing, and what to call the device.
 *
 * A desktop window or a foldable is wide enough for the status and the details side by side; a phone gets
 * the same cards stacked. Nothing here is orientation-locked and nothing opts out of recreation: a resize
 * composes the other layout.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ReceiverScreen(
  state: ReceiverState,
  onRunningChange: (Boolean) -> Unit,
  onStartWithOsChange: (Boolean) -> Unit,
  onOpenOnCastChange: (Boolean) -> Unit,
  onDeviceNameChange: (String) -> Unit,
  modifier: Modifier = Modifier,
  isTelevision: Boolean = false,
) {
  val links = LocalUriHandler.current
  var sponsoring by remember { mutableStateOf(false) }
  Scaffold(
    modifier = modifier,
    topBar = {
      TopAppBar(
        title = {
          Text(
            stringResource(R.string.app_name),
            fontSize = if (isTelevision) 30.sp else 20.sp,
            fontWeight = if (isTelevision) FontWeight.SemiBold else FontWeight.Normal,
          )
        },
        actions = {
          IconButton(onClick = { sponsoring = true }) {
            Icon(
              painter = painterResource(R.drawable.ic_sponsor),
              contentDescription = "Sponsor",
              tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
          }
          IconButton(onClick = { links.openUri("https://github.com/yukarikaname/openchromecast") }) {
            Icon(
              painter = painterResource(R.drawable.ic_github),
              contentDescription = "Source on GitHub",
              tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
          }
        },
      )
    },
  ) { inner ->
    if (sponsoring) {
      SponsorDialog(onDismiss = { sponsoring = false })
    }
    BoxWithConstraints(
      Modifier.fillMaxSize().padding(inner).padding(horizontal = 16.dp, vertical = 8.dp)
    ) {
      val scroll = rememberScrollState()
      if (maxWidth >= TwoPaneWidth) {
        Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
          Column(
            Modifier.weight(1f).verticalScroll(scroll),
            verticalArrangement = Arrangement.spacedBy(16.dp),
          ) {
            StatusCard(state, onRunningChange, isTelevision)
            CastCard(state.cast, isTelevision)
            SwitchCard(
              "Start with OS",
              "Start the receiver when this device boots",
              state.startWithOs,
              onStartWithOsChange,
              isTelevision,
            )
            SwitchCard(
              "Open when casting",
              "Wake the screen and show the picture over other apps; Android asks you to allow it",
              state.openOnCast,
              onOpenOnCastChange,
              isTelevision,
            )
          }
          Column(Modifier.weight(1f).verticalScroll(scroll)) { AboutCard(state, isTelevision, onDeviceNameChange) }
        }
      } else {
        Column(
          Modifier.fillMaxWidth().verticalScroll(scroll),
          verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
          StatusCard(state, onRunningChange, isTelevision)
          CastCard(state.cast, isTelevision)
          SwitchCard(
            "Start with OS",
            "Start the receiver when this device boots",
            state.startWithOs,
            onStartWithOsChange,
            isTelevision,
          )
          SwitchCard(
            "Open when casting",
            "Wake the screen and show the picture over other apps; Android asks you to allow it",
            state.openOnCast,
            onOpenOnCastChange,
            isTelevision,
          )
          AboutCard(state, isTelevision, onDeviceNameChange)
        }
      }
    }
  }
}

@Composable
private fun StatusCard(
  state: ReceiverState,
  onRunningChange: (Boolean) -> Unit,
  isTelevision: Boolean,
) {
  val focus = remember { FocusRequester() }
  var focused by remember { mutableStateOf(false) }
  // A remote has one focusable control on this screen; it starts there rather than after the user finds it.
  // The request waits for a frame: asking before the node is placed is a request nothing hears.
  if (isTelevision) {
    LaunchedEffect(Unit) {
      withFrameNanos { }
      withFrameNanos { }
      focus.requestFocus()
    }
  }
  Card(Modifier.fillMaxWidth()) {
    Row(
      Modifier.fillMaxWidth().padding(if (isTelevision) 24.dp else 16.dp),
      verticalAlignment = Alignment.CenterVertically,
      horizontalArrangement = Arrangement.SpaceBetween,
    ) {
      Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
        // The dot breathes with the theme's motion: an expressive scheme is where the spring comes from.
        val presence by animateFloatAsState(
          targetValue = if (state.running) 1f else 0.25f,
          animationSpec = Motion.defaultSpatialSpec(),
          label = "receiver-presence",
        )
        Box(
          Modifier
            .padding(end = 10.dp)
            .size(10.dp)
            .background(
              color = MaterialTheme.colorScheme.primary.copy(alpha = presence),
              shape = CircleShape,
            )
        )
        Column {
          Text(
            "Receiver",
            style = MaterialTheme.typography.titleMedium,
            fontSize = if (isTelevision) 24.sp else 20.sp,
          )
          AnimatedContent(
            targetState = state.running,
            transitionSpec = {
              fadeIn(Motion.defaultSpatialSpec()) togetherWith
                fadeOut(Motion.fastEffectsSpec())
            },
            label = "receiver-state",
          ) { running ->
            Text(
              if (running) "Advertising on the network" else "Off",
              style = MaterialTheme.typography.bodyMedium,
              color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
          }
        }
      }
      if (isTelevision) {
        // A switch is a touch target; on a television the control is a button the D-pad can land on.
        Button(
          onClick = { onRunningChange(!state.running) },
          modifier =
            Modifier.focusRequester(focus)
              .onFocusChanged { focused = it.isFocused }
              .then(
                if (focused) {
                  Modifier.border(3.dp, MaterialTheme.colorScheme.primary, ButtonDefaults.shape)
                } else {
                  Modifier
                }
              )
              .width(220.dp),
        ) {
          Text(if (state.running) "Stop receiver" else "Start receiver", fontSize = 20.sp)
        }
      } else {
        Switch(checked = state.running, onCheckedChange = onRunningChange)
      }
    }
  }
}

@Composable
private fun SwitchCard(
  title: String,
  detail: String,
  enabled: Boolean,
  onChange: (Boolean) -> Unit,
  isTelevision: Boolean,
) {
  Card(Modifier.fillMaxWidth()) {
    Row(
      Modifier.fillMaxWidth().padding(if (isTelevision) 24.dp else 16.dp),
      verticalAlignment = Alignment.CenterVertically,
      horizontalArrangement = Arrangement.SpaceBetween,
    ) {
      Column(Modifier.weight(1f)) {
        Text(
          title,
          style = MaterialTheme.typography.titleMedium,
          fontSize = if (isTelevision) 24.sp else 20.sp,
        )
        Text(
          detail,
          style = MaterialTheme.typography.bodyMedium,
          color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
      }
      Switch(checked = enabled, onCheckedChange = onChange)
    }
  }
}

@Composable
private fun CastCard(cast: CastInfo?, isTelevision: Boolean) {
  Card(Modifier.fillMaxWidth()) {
    Column(Modifier.fillMaxWidth().padding(if (isTelevision) 24.dp else 16.dp)) {
      Text(
        "Now casting",
        style = MaterialTheme.typography.titleMedium,
        fontSize = if (isTelevision) 24.sp else 20.sp,
      )
      AnimatedContent(
        targetState = cast?.title,
        transitionSpec = {
          fadeIn(Motion.defaultSpatialSpec()) togetherWith
            fadeOut(Motion.fastEffectsSpec())
        },
        label = "cast-title",
      ) { title ->
        Text(
          title ?: "Nothing yet — pick this device from a phone",
          style = MaterialTheme.typography.bodyMedium,
          color = MaterialTheme.colorScheme.onSurfaceVariant,
          fontSize = if (isTelevision) 22.sp else 14.sp,
        )
      }
      if (cast?.app != null) {
        Text(cast.app, style = MaterialTheme.typography.bodySmall)
      }
    }
  }
}

@Composable
private fun AboutCard(
  state: ReceiverState,
  isTelevision: Boolean,
  onDeviceNameChange: (String) -> Unit,
) {
  var renaming by remember { mutableStateOf(false) }
  val context = LocalContext.current
  Card(Modifier.fillMaxWidth()) {
    Column(
      Modifier.fillMaxWidth().padding(if (isTelevision) 24.dp else 16.dp),
      verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
      Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
      ) {
        Text(
          "This device",
          style = MaterialTheme.typography.titleMedium,
          fontSize = if (isTelevision) 24.sp else 20.sp,
        )
        Row {
          TextButton(onClick = { AppLog.share(context) }) { Text("Export log") }
          TextButton(onClick = { renaming = true }) { Text("Rename") }
        }
      }
      Text(
        state.deviceName.ifEmpty { "${Build.MODEL} (${stringResource(R.string.app_name)})" },
        style = MaterialTheme.typography.bodyMedium,
      )
      Text("Cast V2 over TLS, port ${state.port}", style = MaterialTheme.typography.bodySmall)
      Text("mDNS: _googlecast._tcp", style = MaterialTheme.typography.bodySmall)
    }
  }
  if (renaming) {
    DeviceNameDialog(
      initialName = state.deviceName,
      onDismiss = { renaming = false },
      onSave = {
        onDeviceNameChange(it)
        renaming = false
      },
    )
  }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun DeviceNameDialog(initialName: String, onDismiss: () -> Unit, onSave: (String) -> Unit) {
  var name by remember(initialName) { mutableStateOf(initialName) }
  AlertDialog(
    onDismissRequest = onDismiss,
    title = { Text("Receiver name") },
    text = {
      OutlinedTextField(
        value = name,
        onValueChange = { if (it.length <= 64) name = it },
        singleLine = true,
        label = { Text("Shown in the Cast picker") },
        supportingText = { Text("Leave empty to use the device model") },
      )
    },
    confirmButton = { TextButton(onClick = { onSave(name) }) { Text("Save") } },
    dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
  )
}

@Preview(name = "Phone", device = Devices.PHONE, showBackground = true)
@Preview(name = "Tablet", device = Devices.TABLET, showBackground = true)
@Preview(name = "Desktop", device = Devices.DESKTOP, showBackground = true)
@Composable
private fun ReceiverScreenPreview() {
  OpenChromecastTheme {
    ReceiverScreen(
      state = ReceiverState(deviceName = "Pixel (OpenCast Receiver)", running = true),
      onRunningChange = {},
      onStartWithOsChange = {},
      onOpenOnCastChange = {},
      onDeviceNameChange = {},
    )
  }
}

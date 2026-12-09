package io.github.yukarikaname.openchromecast.ui.main

import android.content.ClipData
import android.content.ClipboardManager
import android.widget.Toast
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Card
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp

/** The two wallets the sponsor page lists. An address is not a link, so it is copied rather than opened. */
private data class Wallet(val label: String, val address: String)

private val wallets = listOf(
  Wallet("ETH", "0x0280Edd67D8E6Bc74afC2a8F54c1F40390df6997"),
  Wallet("BTC", "bc1qg4l2p2zjqe9mzyfdwhh9zhnze0frmyxxx7a2vq"),
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SponsorDialog(onDismiss: () -> Unit) {
  val context = LocalContext.current
  AlertDialog(
    onDismissRequest = onDismiss,
    title = { Text("Sponsor") },
    text = {
      Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text(
          "The receiver stays free. Tap an address to copy it.",
          style = MaterialTheme.typography.bodyMedium,
          color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        wallets.forEach { wallet ->
          Card(
            onClick = {
              context.getSystemService(ClipboardManager::class.java)
                ?.setPrimaryClip(ClipData.newPlainText(wallet.label, wallet.address))
              // Android 13 shows its own copy chip; older releases show nothing, so say it here too.
              Toast.makeText(context, "${wallet.label} address copied", Toast.LENGTH_SHORT).show()
            },
            modifier = Modifier.fillMaxWidth(),
          ) {
            Column(Modifier.fillMaxWidth().padding(12.dp)) {
              Text(
                wallet.label,
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.primary,
              )
              Text(wallet.address, style = MaterialTheme.typography.bodySmall, fontFamily = FontFamily.Monospace)
            }
          }
        }
      }
    },
    confirmButton = { TextButton(onClick = onDismiss) { Text("Close") } },
  )
}

package dev.relay.app.ui.more

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.relay.app.BuildConfig
import dev.relay.app.data.Host
import dev.relay.app.data.TouchSettings
import dev.relay.app.ui.components.SectionLabel
import dev.relay.app.ui.components.icon

@Composable
fun MoreScreen(
    hosts: List<Host>,
    currentFingerprint: String?,
    settings: TouchSettings,
    onConnect: (Host) -> Unit,
    onForget: (Host) -> Unit,
    onPairNew: () -> Unit,
    onSettings: ((TouchSettings) -> TouchSettings) -> Unit,
    modifier: Modifier = Modifier,
) {
    var confirmForget by remember { mutableStateOf<Host?>(null) }
    val itemColors = ListItemDefaults.colors(containerColor = MaterialTheme.colorScheme.surfaceContainer)

    Column(
        modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 8.dp),
    ) {
        SectionLabel("Computers")
        Card {
            hosts.forEach { host ->
                val current = host.fingerprint == currentFingerprint
                ListItem(
                    supportingContent = { Text(if (current) "Connected" else "Tap to connect") },
                    leadingContent = { Icon(host.os.icon(), null) },
                    trailingContent = {
                        IconButton(onClick = { confirmForget = host }) { Icon(Icons.Rounded.DeleteOutline, "Forget ${host.displayName}") }
                    },
                    colors = itemColors,
                    modifier = Modifier.clickable(enabled = !current) { onConnect(host) },
                ) { Text(host.displayName) }
                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
            }
            ListItem(
                leadingContent = { Icon(Icons.Rounded.Add, null) },
                colors = itemColors,
                modifier = Modifier.clickable(onClick = onPairNew),
            ) { Text("Pair a new computer") }
        }

        Spacer(Modifier.height(24.dp))
        SectionLabel("Touchpad")
        Card {
            ListItem(
                supportingContent = { Text("Content follows your fingers") },
                trailingContent = {
                    Switch(checked = settings.naturalScroll, onCheckedChange = { v -> onSettings { it.copy(naturalScroll = v) } })
                },
                colors = itemColors,
            ) { Text("Natural scrolling") }
            ListItem(
                supportingContent = { Text("Vibrate on clicks") },
                trailingContent = {
                    Switch(checked = settings.haptics, onCheckedChange = { v -> onSettings { it.copy(haptics = v) } })
                },
                colors = itemColors,
            ) { Text("Haptic feedback") }
            ListItem(
                supportingContent = {
                    @Suppress("DEPRECATION")
                    Slider(
                        value = settings.pointerSpeed,
                        onValueChange = { v -> onSettings { it.copy(pointerSpeed = v) } },
                        valueRange = 0.5f..2.5f,
                    )
                },
                colors = itemColors,
            ) { Text("Pointer speed") }
        }

        Spacer(Modifier.height(24.dp))
        SectionLabel("About")
        Card {
            ListItem(
                supportingContent = { Text("Works on your local network only. Nothing leaves your home.") },
                colors = itemColors,
            ) { Text("Relay ${BuildConfig.VERSION_NAME}") }
        }
        Spacer(Modifier.height(24.dp))
    }

    confirmForget?.let { host ->
        AlertDialog(
            onDismissRequest = { confirmForget = null },
            title = { Text("Forget ${host.displayName}?") },
            text = { Text("You'll need to scan its QR code again to reconnect.") },
            confirmButton = {
                TextButton(onClick = { onForget(host); confirmForget = null }) { Text("Forget") }
            },
            dismissButton = { TextButton(onClick = { confirmForget = null }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun Card(content: @Composable () -> Unit) {
    Surface(
        color = MaterialTheme.colorScheme.surfaceContainer,
        shape = RoundedCornerShape(20.dp),
        modifier = Modifier.fillMaxWidth(),
    ) { Column { content() } }
}

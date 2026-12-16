package dev.relay.app.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.relay.app.data.Host
import dev.relay.app.data.HostOs
import dev.relay.app.net.ConnState
import dev.relay.app.net.DiscoveredHost
import dev.relay.app.net.Updater
import dev.relay.app.ui.components.Banner
import dev.relay.app.ui.components.RelayMark
import dev.relay.app.ui.components.SectionLabel
import dev.relay.app.ui.components.StatusDot
import dev.relay.app.ui.components.icon

private val Online = Color(0xFF22C55E)
private val Busy = Color(0xFFF59E0B)

/** Where a saved computer stands right now. */
enum class Presence { CONNECTED, CONNECTING, ON_NETWORK, AWAY }

fun presenceOf(host: Host, state: ConnState, discovered: List<DiscoveredHost>): Presence = when {
    state is ConnState.Connected && state.host.fingerprint == host.fingerprint -> Presence.CONNECTED
    state is ConnState.Connecting && (state.hostName == host.displayName || state.hostName == host.name) -> Presence.CONNECTING
    discovered.any { it.fingerprint == host.fingerprint } -> Presence.ON_NETWORK
    else -> Presence.AWAY
}

/**
 * The start screen: every paired computer, whether it's reachable now, and a
 * one-tap connect. Paired computers never need pairing again.
 */
@Composable
fun ComputersScreen(
    hosts: List<Host>,
    discovered: List<DiscoveredHost>,
    state: ConnState,
    onOpen: (Host) -> Unit,
    onRename: (Host, String?) -> Unit,
    onForget: (Host) -> Unit,
    onPairNew: () -> Unit,
    update: Updater.State = Updater.State.Idle,
    onUpdate: () -> Unit = {},
) {
    var renaming by remember { mutableStateOf<Host?>(null) }
    var forgetting by remember { mutableStateOf<Host?>(null) }
    val pairedFps = hosts.map { it.fingerprint }.toSet()
    val nearby = discovered.filter { it.fingerprint !in pairedFps }
    // Reachable computers first, then most recently used.
    val sorted = hosts.sortedWith(
        compareBy<Host> { presenceOf(it, state, discovered).ordinal }.thenByDescending { it.lastUsed },
    )

    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        LazyColumn(
            Modifier.weight(1f),
            contentPadding = PaddingValues(horizontal = 16.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            item {
                Row(Modifier.padding(start = 4.dp, top = 8.dp, bottom = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                    RelayMark(44)
                    Spacer(Modifier.width(14.dp))
                    Column {
                        Text("Relay", style = MaterialTheme.typography.headlineSmall)
                        Text(
                            "Choose a computer to control",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
            if (update is Updater.State.Ready) {
                item {
                    Banner(
                        title = "Relay ${update.version} is ready",
                        body = "Update this phone to the latest version. Your computers update themselves.",
                        container = MaterialTheme.colorScheme.primaryContainer,
                        content = MaterialTheme.colorScheme.onPrimaryContainer,
                        action = { Button(onClick = onUpdate) { Text("Update") } },
                    )
                }
            }
            if (state is ConnState.Failed && state.message.isNotBlank()) {
                item {
                    Banner(
                        title = "Couldn't connect",
                        body = state.message,
                        container = MaterialTheme.colorScheme.errorContainer,
                        content = MaterialTheme.colorScheme.onErrorContainer,
                    )
                }
            }
            item { SectionLabel("Your computers", Modifier.padding(top = 4.dp)) }
            items(sorted, key = { it.fingerprint }) { host ->
                ComputerCard(
                    host = host,
                    presence = presenceOf(host, state, discovered),
                    onClick = { onOpen(host) },
                    onRename = { renaming = host },
                    onForget = { forgetting = host },
                    modifier = Modifier.animateItem(),
                )
            }
            if (nearby.isNotEmpty()) {
                item { SectionLabel("Nearby, not paired yet", Modifier.padding(top = 12.dp)) }
                items(nearby, key = { "n-" + it.fingerprint }) { d ->
                    Surface(
                        color = MaterialTheme.colorScheme.surfaceContainerLow,
                        shape = RoundedCornerShape(20.dp),
                        modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(20.dp)).clickable(onClick = onPairNew),
                    ) {
                        Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
                            OsBadge(HostOs.UNKNOWN, active = false)
                            Spacer(Modifier.width(14.dp))
                            Column(Modifier.weight(1f)) {
                                Text(d.serviceName, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text("Scan its code to pair", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            Icon(Icons.Rounded.QrCodeScanner, null, tint = MaterialTheme.colorScheme.primary)
                        }
                    }
                }
            }
        }
        Button(
            onClick = onPairNew,
            modifier = Modifier.fillMaxWidth().navigationBarsPadding().padding(16.dp).height(56.dp),
            shape = RoundedCornerShape(18.dp),
        ) {
            Icon(Icons.Rounded.QrCodeScanner, null)
            Spacer(Modifier.width(10.dp))
            Text("Pair a new computer")
        }
    }

    renaming?.let { host -> RenameDialog(host, onDismiss = { renaming = null }) { onRename(host, it); renaming = null } }
    forgetting?.let { host ->
        AlertDialog(
            onDismissRequest = { forgetting = null },
            title = { Text("Forget ${host.displayName}?") },
            text = { Text("You'll need to scan its pairing code again to use it.") },
            confirmButton = {
                TextButton(onClick = { onForget(host); forgetting = null }) { Text("Forget", color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { forgetting = null }) { Text("Cancel") } },
        )
    }
}

@Composable
fun ComputerCard(
    host: Host,
    presence: Presence,
    onClick: () -> Unit,
    onRename: () -> Unit,
    onForget: () -> Unit,
    modifier: Modifier = Modifier,
    compact: Boolean = false,
) {
    var menu by remember { mutableStateOf(false) }
    val connected = presence == Presence.CONNECTED
    Surface(
        color = if (connected) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceContainer,
        contentColor = if (connected) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurface,
        shape = RoundedCornerShape(22.dp),
        modifier = modifier.fillMaxWidth().clip(RoundedCornerShape(22.dp)).clickable(onClick = onClick),
    ) {
        Row(
            Modifier.padding(start = 16.dp, top = if (compact) 12.dp else 16.dp, bottom = if (compact) 12.dp else 16.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OsBadge(host.os, active = connected)
            Spacer(Modifier.width(14.dp))
            Column(Modifier.weight(1f)) {
                Text(host.displayName, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (host.customName != null && host.customName != host.name && !compact) {
                    Text(
                        host.name,
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Spacer(Modifier.height(4.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    when (presence) {
                        Presence.CONNECTING -> CircularProgressIndicator(Modifier.size(10.dp), strokeWidth = 1.5.dp)
                        Presence.CONNECTED, Presence.ON_NETWORK -> StatusDot(Online)
                        Presence.AWAY -> StatusDot(MaterialTheme.colorScheme.outline)
                    }
                    Spacer(Modifier.width(6.dp))
                    Text(
                        when (presence) {
                            Presence.CONNECTED -> "Connected · tap to open"
                            Presence.CONNECTING -> "Connecting…"
                            Presence.ON_NETWORK -> "On this Wi-Fi · tap to connect"
                            Presence.AWAY -> "Not found on this Wi-Fi" + lastUsedSuffix(host.lastUsed)
                        },
                        style = MaterialTheme.typography.bodySmall,
                        color = when (presence) {
                            Presence.CONNECTED -> MaterialTheme.colorScheme.onPrimaryContainer
                            Presence.CONNECTING -> Busy
                            else -> MaterialTheme.colorScheme.onSurfaceVariant
                        },
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            Box {
                IconButton(onClick = { menu = true }) { Icon(Icons.Rounded.MoreVert, "Options for ${host.displayName}") }
                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                    DropdownMenuItem(
                        text = { Text("Rename") },
                        leadingIcon = { Icon(Icons.Rounded.Edit, null) },
                        onClick = { menu = false; onRename() },
                    )
                    DropdownMenuItem(
                        text = { Text("Forget", color = MaterialTheme.colorScheme.error) },
                        leadingIcon = { Icon(Icons.Rounded.DeleteOutline, null, tint = MaterialTheme.colorScheme.error) },
                        onClick = { menu = false; onForget() },
                    )
                }
            }
            if (!compact) Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, null, Modifier.padding(end = 8.dp))
        }
    }
}

/** The computer's OS mark on a soft tile. */
@Composable
fun OsBadge(os: HostOs, active: Boolean, size: Int = 48) {
    Box(
        Modifier
            .size(size.dp)
            .clip(RoundedCornerShape((size * 0.3f).dp))
            .background(if (active) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.surfaceContainerHighest),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            if (os == HostOs.UNKNOWN) Icons.Rounded.Computer else os.icon(),
            when (os) {
                HostOs.MACOS -> "Mac"
                HostOs.WINDOWS -> "Windows PC"
                HostOs.UNKNOWN -> "Computer"
            },
            Modifier.size((size * 0.5f).dp),
            tint = if (active) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurface,
        )
    }
}

@Composable
private fun RenameDialog(host: Host, onDismiss: () -> Unit, onSave: (String?) -> Unit) {
    var text by remember { mutableStateOf(host.displayName) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Rename computer") },
        text = {
            Column {
                OutlinedTextField(
                    value = text,
                    onValueChange = { text = it.take(40) },
                    singleLine = true,
                    label = { Text("Name on this phone") },
                    modifier = Modifier.fillMaxWidth(),
                )
                if (host.customName != null) {
                    TextButton(onClick = { onSave(null) }, modifier = Modifier.padding(top = 4.dp)) {
                        Text("Use “${host.name}”")
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = { onSave(text) }, enabled = text.isNotBlank()) { Text("Save") } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

private fun lastUsedSuffix(lastUsed: Long): String {
    if (lastUsed <= 0) return ""
    val mins = (System.currentTimeMillis() - lastUsed) / 60_000
    return " · used " + when {
        mins < 1 -> "just now"
        mins < 60 -> "${mins} min ago"
        mins < 60 * 24 -> "${mins / 60} h ago"
        else -> "${mins / (60 * 24)} d ago"
    }
}

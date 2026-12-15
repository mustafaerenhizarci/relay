package dev.relay.app.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.GridView
import androidx.compose.material.icons.rounded.MoreHoriz
import androidx.compose.material.icons.rounded.TouchApp
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.relay.app.RelayApp
import dev.relay.app.data.Host
import dev.relay.app.net.ConnState
import dev.relay.app.net.FailReason
import dev.relay.app.ui.apps.AppsScreen
import dev.relay.app.ui.components.Banner
import dev.relay.app.ui.components.StatusDot
import dev.relay.app.ui.components.icon
import dev.relay.app.ui.media.VolumeScreen
import dev.relay.app.ui.more.MoreScreen
import dev.relay.app.ui.pair.PairScreen
import dev.relay.app.ui.touchpad.TouchpadScreen

private enum class Tab(val label: String, val icon: ImageVector) {
    TOUCHPAD("Touchpad", Icons.Rounded.TouchApp),
    APPS("Apps", Icons.Rounded.GridView),
    MEDIA("Volume", Icons.AutoMirrored.Rounded.VolumeUp),
    MORE("More", Icons.Rounded.MoreHoriz),
}

@Composable
fun RelayRoot(app: RelayApp) {
    val hosts by app.hosts.hosts.collectAsState()
    val state by app.client.state.collectAsState()
    val discovered by app.discovery.hosts.collectAsState()
    var pairing by rememberSaveable { mutableStateOf(false) }

    // Leave the pairing screen once the new computer is connected.
    val connected = state as? ConnState.Connected
    if (pairing && connected != null && connected.host.lastUsed > 0 &&
        System.currentTimeMillis() - connected.host.lastUsed < 5000
    ) {
        pairing = false
    }

    if (hosts.isEmpty() || pairing) {
        BackHandler(enabled = pairing && hosts.isNotEmpty()) { pairing = false }
        PairScreen(
            state = state,
            discovered = discovered,
            paired = hosts,
            onPair = app.client::pair,
            onConnect = { app.client.connect(it); pairing = false },
            onBack = if (hosts.isNotEmpty()) ({ pairing = false }) else null,
        )
    } else {
        MainScreen(app, hosts, state, onPairNew = { pairing = true })
    }
}

@Composable
private fun MainScreen(app: RelayApp, hosts: List<Host>, state: ConnState, onPairNew: () -> Unit) {
    var tab by rememberSaveable { mutableStateOf(Tab.TOUCHPAD) }
    val settings by app.settings.touch.collectAsState()
    val volume by app.client.volume.collectAsState()
    val permission by app.client.inputPermission.collectAsState()
    val current = (state as? ConnState.Connected)?.host
    val shown = current ?: hosts.first()

    Scaffold(
        containerColor = MaterialTheme.colorScheme.background,
        topBar = { ConnectionBar(shown, state, onRetry = { app.client.connect(shown) }) },
        bottomBar = {
            NavigationBar(containerColor = MaterialTheme.colorScheme.surfaceContainerLowest) {
                Tab.entries.forEach { t ->
                    NavigationBarItem(
                        selected = tab == t,
                        onClick = { tab = t },
                        icon = { Icon(t.icon, null) },
                        label = { Text(t.label) },
                    )
                }
            }
        },
    ) { padding ->
        Column(Modifier.fillMaxSize().padding(padding).imePadding()) {
            AnimatedVisibility(visible = current != null && !permission, enter = expandVertically(), exit = shrinkVertically()) {
                Banner(
                    title = "Allow Relay on your Mac",
                    body = "Open System Settings → Privacy & Security → Accessibility on ${shown.name} and turn on Relay. Until then the mouse and keyboard won't respond.",
                    container = MaterialTheme.colorScheme.tertiaryContainer,
                    content = MaterialTheme.colorScheme.onTertiaryContainer,
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                )
            }
            Box(Modifier.weight(1f)) {
                when (tab) {
                    Tab.TOUCHPAD -> TouchpadScreen(app.client, settings, shown.os)
                    Tab.APPS -> AppsScreen(app.client, shown.os, settings.haptics)
                    Tab.MEDIA -> VolumeScreen(app.client, volume)
                    Tab.MORE -> MoreScreen(
                        hosts = hosts,
                        currentFingerprint = current?.fingerprint,
                        settings = settings,
                        onConnect = app.client::connect,
                        onForget = { app.client.forget(it.fingerprint) },
                        onPairNew = onPairNew,
                        onSettings = app.settings::update,
                    )
                }
            }
        }
    }
}

@Composable
private fun ConnectionBar(host: Host, state: ConnState, onRetry: () -> Unit) {
    val (label, color) = when (state) {
        is ConnState.Connected -> "Connected" to Color(0xFF22C55E)
        is ConnState.Connecting -> (if (state.retrying) "Reconnecting…" else "Connecting…") to Color(0xFFF59E0B)
        is ConnState.Failed -> when (state.reason) {
            FailReason.UPDATE_NEEDED -> "Update needed"
            else -> "Not connected"
        } to MaterialTheme.colorScheme.error
        ConnState.Idle -> "Not connected" to MaterialTheme.colorScheme.onSurfaceVariant
    }
    Column(Modifier.statusBarsPadding()) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(host.os.icon(), null, tint = MaterialTheme.colorScheme.primary)
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text(host.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Row(verticalAlignment = Alignment.CenterVertically) {
                    StatusDot(color)
                    Spacer(Modifier.width(6.dp))
                    Text(label, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            if (state is ConnState.Failed || state is ConnState.Idle) {
                TextButton(onClick = onRetry) { Text("Connect") }
            }
        }
        if (state is ConnState.Failed && state.message.isNotBlank()) {
            Text(
                state.message,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.error,
                modifier = Modifier.padding(horizontal = 20.dp).padding(bottom = 8.dp),
            )
        }
    }
}

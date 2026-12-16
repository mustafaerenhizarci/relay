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
import androidx.compose.material.icons.rounded.UnfoldMore
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.runtime.remember
import dev.relay.app.net.DiscoveredHost
import dev.relay.app.ui.home.ComputerCard
import dev.relay.app.ui.home.ComputersScreen
import dev.relay.app.ui.home.OsBadge
import dev.relay.app.ui.home.presenceOf
import androidx.compose.material.icons.rounded.PlayCircle
import androidx.compose.material.icons.rounded.Speed
import dev.relay.app.ui.system.SystemScreen
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.ExperimentalLayoutApi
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
import dev.relay.app.ui.media.MediaScreen
import dev.relay.app.ui.more.MoreScreen
import dev.relay.app.ui.pair.PairScreen
import dev.relay.app.ui.touchpad.TouchpadScreen

private enum class Tab(val label: String, val icon: ImageVector) {
    TOUCHPAD("Touchpad", Icons.Rounded.TouchApp),
    APPS("Apps", Icons.Rounded.GridView),
    MEDIA("Media", Icons.Rounded.PlayCircle),
    SYSTEM("System", Icons.Rounded.Speed),
    MORE("More", Icons.Rounded.MoreHoriz),
}

@Composable
fun RelayRoot(app: RelayApp) {
    val hosts by app.hosts.hosts.collectAsState()
    val state by app.client.state.collectAsState()
    val update by app.updater.state.collectAsState()
    val context = androidx.compose.ui.platform.LocalContext.current
    val discovered by app.discovery.hosts.collectAsState()
    var pairing by rememberSaveable { mutableStateOf(false) }
    // A cold start shows the computer list; picking one opens the controls.
    var inControls by rememberSaveable { mutableStateOf(state is ConnState.Connected) }
    var selected by rememberSaveable { mutableStateOf((state as? ConnState.Connected)?.host?.fingerprint) }

    fun open(host: Host) {
        selected = host.fingerprint
        app.client.connect(host)
        inControls = true
    }

    // Leave the pairing screen once the new computer is connected.
    val connected = state as? ConnState.Connected
    if (pairing && connected != null && connected.host.lastUsed > 0 &&
        System.currentTimeMillis() - connected.host.lastUsed < 5000
    ) {
        pairing = false
        selected = connected.host.fingerprint
        inControls = true
    }

    when {
        hosts.isEmpty() || pairing -> {
            BackHandler(enabled = pairing && hosts.isNotEmpty()) { pairing = false }
            PairScreen(
                state = state,
                discovered = discovered,
                paired = hosts,
                onPair = app.client::pair,
                onConnect = { open(it); pairing = false },
                onBack = if (hosts.isNotEmpty()) ({ pairing = false }) else null,
            )
        }
        !inControls -> ComputersScreen(
            hosts = hosts,
            discovered = discovered,
            state = state,
            onOpen = ::open,
            onRename = { host, name -> app.hosts.rename(host.fingerprint, name) },
            onForget = { app.client.forget(it.fingerprint) },
            onPairNew = { pairing = true },
            update = update,
            onUpdate = { app.updater.install(context) },
        )
        else -> {
            BackHandler { inControls = false }
            val shown = hosts.firstOrNull { it.fingerprint == selected }
                ?: connected?.host?.let { c -> hosts.firstOrNull { it.fingerprint == c.fingerprint } }
                ?: hosts.first()
            MainScreen(
                app = app,
                hosts = hosts,
                shown = shown,
                state = state,
                discovered = discovered,
                onSwitch = ::open,
                onAllComputers = { inControls = false },
                onPairNew = { pairing = true },
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class, ExperimentalMaterial3Api::class)
@Composable
private fun MainScreen(
    app: RelayApp,
    hosts: List<Host>,
    shown: Host,
    state: ConnState,
    discovered: List<DiscoveredHost>,
    onSwitch: (Host) -> Unit,
    onAllComputers: () -> Unit,
    onPairNew: () -> Unit,
) {
    var switcher by remember { mutableStateOf(false) }
    var tab by rememberSaveable { mutableStateOf(Tab.TOUCHPAD) }
    val settings by app.settings.touch.collectAsState()
    val volume by app.client.volume.collectAsState()
    val permission by app.client.inputPermission.collectAsState()
    val current = (state as? ConnState.Connected)?.host

    Scaffold(
        containerColor = MaterialTheme.colorScheme.background,
        topBar = {
            ConnectionBar(shown, state, onRetry = { app.client.connect(shown) }, onSwitch = { switcher = true })
        },
        bottomBar = {
            // The keyboard covers the tab bar anyway; dropping it keeps the
            // keyboard toolbar flush against the keyboard.
            if (!WindowInsets.isImeVisible) NavigationBar(containerColor = MaterialTheme.colorScheme.surfaceContainerLowest) {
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
        // consumeWindowInsets stops imePadding from adding the navigation-bar
        // inset a second time on top of the Scaffold padding.
        Column(Modifier.fillMaxSize().padding(padding).consumeWindowInsets(padding).imePadding()) {
            AnimatedVisibility(visible = current != null && !permission, enter = expandVertically(), exit = shrinkVertically()) {
                Banner(
                    title = "Allow Relay on your Mac",
                    body = "Open System Settings → Privacy & Security → Accessibility on ${shown.displayName} and switch Relay on. Relay clears outdated entries itself, so an old switch that's already on doesn't count.",
                    container = MaterialTheme.colorScheme.tertiaryContainer,
                    content = MaterialTheme.colorScheme.onTertiaryContainer,
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                )
            }
            Box(Modifier.weight(1f)) {
                when (tab) {
                    Tab.TOUCHPAD -> TouchpadScreen(app.client, settings, shown.os)
                    Tab.APPS -> AppsScreen(app.client, shown.os, settings.haptics)
                    Tab.MEDIA -> MediaScreen(app.client, volume, settings.haptics)
                    Tab.SYSTEM -> SystemScreen(app.client, shown.os, settings.haptics)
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
    if (switcher) {
        ModalBottomSheet(onDismissRequest = { switcher = false }) {
            Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(horizontal = 16.dp).padding(bottom = 12.dp)) {
                Text("Switch computer", style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(start = 8.dp, bottom = 12.dp))
                hosts.forEach { h ->
                    ComputerCard(
                        host = h,
                        presence = presenceOf(h, state, discovered),
                        onClick = { switcher = false; onSwitch(h) },
                        onRename = { switcher = false; onAllComputers() },
                        onForget = { app.client.forget(h.fingerprint) },
                        compact = true,
                        modifier = Modifier.padding(bottom = 8.dp),
                    )
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    TextButton(onClick = { switcher = false; onAllComputers() }) { Text("All computers") }
                    TextButton(onClick = { switcher = false; onPairNew() }) { Text("Pair new") }
                }
            }
        }
    }
}

@Composable
private fun ConnectionBar(host: Host, state: ConnState, onRetry: () -> Unit, onSwitch: () -> Unit) {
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
            Modifier.fillMaxWidth().clickable(onClick = onSwitch).padding(horizontal = 16.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OsBadge(host.os, active = state is ConnState.Connected, size = 40)
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f, fill = false)) {
                Text(host.displayName, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Row(verticalAlignment = Alignment.CenterVertically) {
                    StatusDot(color)
                    Spacer(Modifier.width(6.dp))
                    Text(label, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            Icon(Icons.Rounded.UnfoldMore, "Switch computer", Modifier.padding(start = 4.dp).size(18.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
            Spacer(Modifier.weight(1f))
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

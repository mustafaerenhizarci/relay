package dev.relay.app.ui.pair

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.relay.app.data.Host
import dev.relay.app.net.ConnState
import dev.relay.app.net.DiscoveredHost
import dev.relay.app.net.FailReason
import dev.relay.app.net.PairingInfo
import dev.relay.app.ui.components.Banner
import dev.relay.app.ui.components.RelayMark
import dev.relay.app.ui.components.SectionLabel
import dev.relay.app.ui.components.icon
import dev.relay.app.ui.components.scanQr

@Composable
fun PairScreen(
    state: ConnState,
    discovered: List<DiscoveredHost>,
    paired: List<Host>,
    onPair: (PairingInfo) -> Unit,
    onConnect: (Host) -> Unit,
    onBack: (() -> Unit)?,
) {
    val context = LocalContext.current
    var error by remember { mutableStateOf<String?>(null) }
    val busy = state is ConnState.Connecting
    val failure = (state as? ConnState.Failed)
        ?.takeIf { it.reason == FailReason.PAIRING_REJECTED || it.reason == FailReason.UNREACHABLE }
        ?.message

    Column(
        Modifier
            .fillMaxSize()
            .statusBarsPadding()
            .navigationBarsPadding()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Row(Modifier.fillMaxWidth().height(56.dp), verticalAlignment = Alignment.CenterVertically) {
            if (onBack != null) {
                IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Back") }
            }
        }
        Spacer(Modifier.height(24.dp))
        RelayMark(80)
        Spacer(Modifier.height(28.dp))
        Text(
            "Control your computer\nfrom your phone",
            style = MaterialTheme.typography.headlineMedium,
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(12.dp))
        Text(
            "Touchpad, keyboard and volume for your Mac or PC, over your home Wi-Fi.",
            style = MaterialTheme.typography.bodyLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(32.dp))

        Surface(
            color = MaterialTheme.colorScheme.surfaceContainer,
            shape = RoundedCornerShape(24.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                Step(1, "Install Relay on your Mac or Windows PC and open it.")
                Step(2, "A QR code appears in its window (or choose “Pair new phone” from the menu bar / tray icon).")
                Step(3, "Scan it. Both devices must be on the same Wi-Fi.")
            }
        }
        Spacer(Modifier.height(20.dp))

        AnimatedVisibility(visible = (error ?: failure) != null) {
            Banner(
                title = "Couldn't pair",
                body = error ?: failure.orEmpty(),
                container = MaterialTheme.colorScheme.errorContainer,
                content = MaterialTheme.colorScheme.onErrorContainer,
                modifier = Modifier.padding(bottom = 16.dp),
            )
        }

        Button(
            onClick = {
                error = null
                scanQr(
                    context,
                    onResult = { raw ->
                        val info = PairingInfo.parse(raw)
                        if (info == null) error = "That QR code isn't from Relay. Scan the code shown in the Relay window on your computer."
                        else onPair(info)
                    },
                    onError = { error = it },
                )
            },
            enabled = !busy,
            modifier = Modifier.fillMaxWidth().height(56.dp),
            shape = RoundedCornerShape(18.dp),
        ) {
            if (busy) {
                CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = MaterialTheme.colorScheme.onPrimary)
                Spacer(Modifier.width(12.dp))
                Text("Connecting to ${state.hostName}…")
            } else {
                Icon(Icons.Rounded.QrCodeScanner, null)
                Spacer(Modifier.width(10.dp))
                Text("Scan QR code")
            }
        }

        val pairedFps = paired.map { it.fingerprint }.toSet()
        val reconnectable = paired.filter { p -> discovered.any { it.fingerprint == p.fingerprint } }
        val unpaired = discovered.filter { it.fingerprint !in pairedFps }
        if (reconnectable.isNotEmpty() || unpaired.isNotEmpty()) {
            Spacer(Modifier.height(28.dp))
            SectionLabel("On this network", Modifier.fillMaxWidth())
            Surface(
                color = MaterialTheme.colorScheme.surfaceContainer,
                shape = RoundedCornerShape(20.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column {
                    reconnectable.forEach { host ->
                        ListItem(
                            supportingContent = { Text("Paired · tap to connect") },
                            leadingContent = { Icon(host.os.icon(), null) },
                            colors = ListItemDefaults.colors(containerColor = MaterialTheme.colorScheme.surfaceContainer),
                            modifier = Modifier.clickable { onConnect(host) },
                        ) { Text(host.displayName) }
                    }
                    unpaired.forEach { d ->
                        ListItem(
                            supportingContent = { Text("Scan the QR code on this computer to pair") },
                            leadingContent = { Icon(dev.relay.app.data.HostOs.UNKNOWN.icon(), null) },
                            colors = ListItemDefaults.colors(containerColor = MaterialTheme.colorScheme.surfaceContainer),
                        ) { Text(d.serviceName) }
                    }
                }
            }
        }
        Spacer(Modifier.height(32.dp))
    }
}

@Composable
private fun Step(n: Int, text: String) {
    Row(verticalAlignment = Alignment.Top) {
        Surface(
            color = MaterialTheme.colorScheme.primaryContainer,
            contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
            shape = CircleShape,
            modifier = Modifier.size(26.dp),
        ) {
            Text(
                "$n",
                style = MaterialTheme.typography.labelLarge,
                textAlign = TextAlign.Center,
                modifier = Modifier.padding(top = 3.dp),
            )
        }
        Spacer(Modifier.width(14.dp))
        Text(text, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 3.dp))
    }
}

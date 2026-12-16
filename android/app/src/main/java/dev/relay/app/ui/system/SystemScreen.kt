package dev.relay.app.ui.system

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Logout
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.DesktopAccessDisabled
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.PowerSettingsNew
import androidx.compose.material.icons.rounded.RestartAlt
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.relay.app.data.HostOs
import dev.relay.app.net.RelayClient
import dev.relay.app.net.Stats
import dev.relay.app.ui.common.rememberHaptics
import dev.relay.app.ui.components.SectionLabel
import dev.relay.proto.PowerAction
import java.util.Locale

/** Live CPU / memory / disk / battery figures and power controls. */
@Composable
fun SystemScreen(client: RelayClient, os: HostOs, hapticsOn: Boolean, modifier: Modifier = Modifier) {
    // Figures only flow while this screen is visible (~50 bytes/s).
    DisposableEffect(client) {
        client.watchStats(true)
        onDispose { client.watchStats(false) }
    }
    val stats by client.stats.collectAsState()
    val info by client.systemInfo.collectAsState()
    val haptics = rememberHaptics(hapticsOn)
    val snackbar = remember { SnackbarHostState() }
    LaunchedEffect(client) { client.errors.collect { snackbar.showSnackbar(it) } }
    var confirm by remember { mutableStateOf<PowerChoice?>(null) }

    fun run(choice: PowerChoice) {
        if (choice.confirm) {
            haptics.heavy()
            confirm = choice
        } else {
            haptics.click()
            client.power(choice.action)
        }
    }

    Box(modifier.fillMaxSize()) {
        Column(
            Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            info?.let { i ->
                Column(Modifier.padding(horizontal = 4.dp)) {
                    Text(i.osName.ifBlank { os.label() }, style = MaterialTheme.typography.titleMedium)
                    Text(
                        buildString {
                            append(i.cpuName)
                            if (i.cores > 0) append(" · ${i.cores} cores")
                            stats?.let { append(" · up ${uptime(it.uptimeSecs)}") }
                        },
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }

            val s = stats
            if (s == null) {
                Box(Modifier.fillMaxWidth().height(180.dp), contentAlignment = Alignment.Center) {
                    CircularProgressIndicator()
                }
            } else {
                Gauges(s)
                if (s.top.isNotEmpty()) BusiestApps(s)
            }

            SectionLabel("Power", Modifier.padding(top = 8.dp))
            val choices = powerChoices(os)
            choices.chunked(3).forEach { row ->
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    row.forEach { c ->
                        PowerButton(c, Modifier.weight(1f)) { run(c) }
                    }
                    repeat(3 - row.size) { Spacer(Modifier.weight(1f)) }
                }
            }
            Text(
                "Sleep and shut down end the connection. Relay reconnects when the computer is back.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 4.dp, vertical = 4.dp),
            )
        }
        SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter))
    }

    confirm?.let { c ->
        AlertDialog(
            onDismissRequest = { confirm = null },
            title = { Text("${c.label} the computer?") },
            text = { Text("Apps are asked to close first; unsaved work may prompt on the computer.") },
            confirmButton = {
                TextButton(onClick = {
                    haptics.double()
                    client.power(c.action)
                    confirm = null
                }) { Text(c.label, color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { confirm = null }) { Text("Cancel") } },
        )
    }
}

private data class PowerChoice(
    val label: String,
    val icon: ImageVector,
    val action: PowerAction,
    val confirm: Boolean = false,
)

private fun powerChoices(os: HostOs) = listOf(
    PowerChoice("Lock", Icons.Rounded.Lock, PowerAction.POWER_LOCK),
    PowerChoice("Sleep", Icons.Rounded.Bedtime, PowerAction.POWER_SLEEP),
    PowerChoice("Screen off", Icons.Rounded.DesktopAccessDisabled, PowerAction.POWER_DISPLAY_OFF),
    PowerChoice("Restart", Icons.Rounded.RestartAlt, PowerAction.POWER_RESTART, confirm = true),
    PowerChoice("Shut down", Icons.Rounded.PowerSettingsNew, PowerAction.POWER_SHUT_DOWN, confirm = true),
    PowerChoice(
        if (os == HostOs.MACOS) "Log out" else "Sign out",
        Icons.AutoMirrored.Rounded.Logout,
        PowerAction.POWER_SIGN_OUT,
        confirm = true,
    ),
)

@Composable
private fun PowerButton(choice: PowerChoice, modifier: Modifier, onClick: () -> Unit) {
    val danger = choice.confirm
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(18.dp),
        color = if (danger) MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.55f)
        else MaterialTheme.colorScheme.surfaceContainerHigh,
        contentColor = if (danger) MaterialTheme.colorScheme.onErrorContainer
        else MaterialTheme.colorScheme.onSurface,
        modifier = modifier.height(84.dp),
    ) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            Icon(choice.icon, null, Modifier.size(26.dp))
            Spacer(Modifier.height(6.dp))
            Text(choice.label, style = MaterialTheme.typography.labelMedium, maxLines = 1)
        }
    }
}

@Composable
private fun Gauges(s: Stats) {
    val gauges = buildList {
        add(GaugeData("CPU", s.cpuPercent / 100f, "${s.cpuPercent.toInt()}%", null))
        add(
            GaugeData(
                "Memory",
                fraction(s.memoryUsed, s.memoryTotal),
                "${percent(s.memoryUsed, s.memoryTotal)}%",
                "${gb(s.memoryUsed)} of ${gb(s.memoryTotal)}",
            ),
        )
        if (s.diskTotal > 0) {
            add(
                GaugeData(
                    "Disk",
                    fraction(s.diskUsed, s.diskTotal),
                    "${percent(s.diskUsed, s.diskTotal)}%",
                    "${gb(s.diskTotal - s.diskUsed)} free",
                ),
            )
        }
        if (s.batteryPercent >= 0) {
            add(
                GaugeData(
                    "Battery",
                    s.batteryPercent / 100f,
                    "${s.batteryPercent}%",
                    if (s.charging) "Charging" else "On battery",
                    battery = true,
                ),
            )
        }
    }
    gauges.chunked(2).forEach { row ->
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            row.forEach { Gauge(it, Modifier.weight(1f)) }
            if (row.size == 1) Spacer(Modifier.weight(1f))
        }
    }
}

private data class GaugeData(
    val label: String,
    val value: Float,
    val text: String,
    val detail: String?,
    val battery: Boolean = false,
)

@Composable
private fun Gauge(g: GaugeData, modifier: Modifier) {
    val animated by animateFloatAsState(g.value.coerceIn(0f, 1f), tween(600), label = g.label)
    // Busy = warm colour; a low battery is the warning case instead.
    val warn = if (g.battery) g.value < 0.2f else g.value > 0.85f
    val color = when {
        warn -> MaterialTheme.colorScheme.error
        g.battery -> Color(0xFF22C55E)
        else -> MaterialTheme.colorScheme.primary
    }
    Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surfaceContainer, modifier = modifier) {
        Column(Modifier.padding(16.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Box(contentAlignment = Alignment.Center, modifier = Modifier.size(96.dp)) {
                CircularProgressIndicator(
                    progress = { animated },
                    color = color,
                    trackColor = MaterialTheme.colorScheme.surfaceContainerHighest,
                    strokeWidth = 9.dp,
                    strokeCap = StrokeCap.Round,
                    modifier = Modifier.size(96.dp),
                )
                Text(g.text, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
            }
            Spacer(Modifier.height(10.dp))
            Text(g.label, style = MaterialTheme.typography.labelLarge)
            Text(
                g.detail ?: " ",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun BusiestApps(s: Stats) {
    Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surfaceContainer) {
        Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text("Busiest apps", style = MaterialTheme.typography.titleSmall)
            s.top.forEach { p ->
                Column {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            p.name,
                            style = MaterialTheme.typography.bodyMedium,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f),
                        )
                        Text(
                            "${String.format(Locale.US, "%.0f", p.cpuPercent)}% · ${mb(p.memoryBytes)}",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Spacer(Modifier.height(4.dp))
                    LinearProgressIndicator(
                        progress = { (p.cpuPercent / 100f).coerceIn(0f, 1f) },
                        strokeCap = StrokeCap.Round,
                        modifier = Modifier.fillMaxWidth().height(4.dp),
                    )
                }
            }
            Text(
                "CPU is per core, so a busy app can pass 100%.",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

private fun HostOs.label() = when (this) {
    HostOs.MACOS -> "Mac"
    HostOs.WINDOWS -> "Windows PC"
    else -> "Computer"
}

private fun fraction(used: Long, total: Long) = if (total > 0) used.toFloat() / total else 0f
private fun percent(used: Long, total: Long) = (fraction(used, total) * 100).toInt()
private fun gb(bytes: Long) = String.format(Locale.US, "%.1f GB", bytes / 1_073_741_824.0)
private fun mb(bytes: Long) = if (bytes >= 1_073_741_824) gb(bytes) else "${bytes / 1_048_576} MB"

private fun uptime(secs: Long): String {
    val d = secs / 86_400
    val h = (secs % 86_400) / 3_600
    val m = (secs % 3_600) / 60
    return when {
        d > 0 -> "${d}d ${h}h"
        h > 0 -> "${h}h ${m}m"
        else -> "${m}m"
    }
}

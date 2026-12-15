package dev.relay.app.ui.media

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.foundation.shape.CircleShape
import dev.relay.app.ui.common.rememberHaptics
import dev.relay.proto.MediaAction
import androidx.compose.material.icons.automirrored.rounded.VolumeDown
import androidx.compose.material.icons.automirrored.rounded.VolumeOff
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.FilledTonalIconToggleButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.relay.app.net.RelayClient
import dev.relay.app.net.Volume
import kotlin.math.roundToInt

@Composable
fun MediaScreen(client: RelayClient, volume: Volume?, hapticsOn: Boolean, modifier: Modifier = Modifier) {
    val haptics = rememberHaptics(hapticsOn)
    // While dragging, show the finger's value instead of the computer's echo.
    var dragging by remember { mutableStateOf<Float?>(null) }
    val level = dragging ?: volume?.level ?: 0f
    val muted = volume?.muted == true

    Column(
        modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp, vertical = 16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Transport(
            onPrevious = { haptics.click(); client.media(MediaAction.MEDIA_PREVIOUS) },
            onPlayPause = { haptics.heavy(); client.media(MediaAction.MEDIA_PLAY_PAUSE) },
            onNext = { haptics.click(); client.media(MediaAction.MEDIA_NEXT) },
        )
        Spacer(Modifier.height(40.dp))
        Text(
            if (volume == null) "–" else if (muted) "Muted" else "${(level * 100).roundToInt()}",
            style = MaterialTheme.typography.displayMedium,
            color = if (muted) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface,
        )
        Text("Computer volume", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Spacer(Modifier.height(36.dp))

        @Suppress("DEPRECATION") // the value overload fits a two-way synced level
        Slider(
            value = level,
            onValueChange = {
                dragging = it
                client.setVolume(it)
            },
            onValueChangeFinished = { dragging = null },
            enabled = volume != null,
            modifier = Modifier.fillMaxWidth(),
        )
        Spacer(Modifier.height(28.dp))

        Row(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
            FilledTonalIconButton(onClick = { haptics.tick(); client.stepVolume(-0.0625f) }, modifier = Modifier.size(64.dp), shape = RoundedCornerShape(20.dp)) {
                Icon(Icons.AutoMirrored.Rounded.VolumeDown, "Volume down")
            }
            FilledTonalIconToggleButton(
                checked = muted,
                onCheckedChange = { haptics.click(); client.setMuted(it) },
                modifier = Modifier.size(80.dp),
                shape = RoundedCornerShape(26.dp),
            ) {
                Icon(if (muted) Icons.AutoMirrored.Rounded.VolumeOff else Icons.AutoMirrored.Rounded.VolumeUp, "Mute", Modifier.size(32.dp))
            }
            FilledTonalIconButton(onClick = { haptics.tick(); client.stepVolume(0.0625f) }, modifier = Modifier.size(64.dp), shape = RoundedCornerShape(20.dp)) {
                Icon(Icons.AutoMirrored.Rounded.VolumeUp, "Volume up")
            }
        }
        Spacer(Modifier.height(40.dp))
        Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = RoundedCornerShape(16.dp)) {
            Text(
                "Tip: your phone's volume buttons control the computer while Relay is open. Play/pause works with Music, Spotify, YouTube in the browser and most players.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
                modifier = Modifier.padding(14.dp),
            )
        }
    }
}

/** Previous · Play/Pause · Next, sized for blind thumbs. */
@Composable
private fun Transport(onPrevious: () -> Unit, onPlayPause: () -> Unit, onNext: () -> Unit) {
    Row(horizontalArrangement = Arrangement.spacedBy(20.dp), verticalAlignment = Alignment.CenterVertically) {
        FilledTonalIconButton(onClick = onPrevious, modifier = Modifier.size(68.dp), shape = CircleShape) {
            Icon(Icons.Rounded.SkipPrevious, "Previous", Modifier.size(32.dp))
        }
        FilledIconButton(onClick = onPlayPause, modifier = Modifier.size(104.dp), shape = CircleShape) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Rounded.PlayArrow, null, Modifier.size(36.dp))
                Icon(Icons.Rounded.Pause, "Play or pause", Modifier.size(30.dp))
            }
        }
        FilledTonalIconButton(onClick = onNext, modifier = Modifier.size(68.dp), shape = CircleShape) {
            Icon(Icons.Rounded.SkipNext, "Next", Modifier.size(32.dp))
        }
    }
}

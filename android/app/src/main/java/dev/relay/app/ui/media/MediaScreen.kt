package dev.relay.app.ui.media

import android.graphics.Bitmap
import android.os.SystemClock
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.VolumeDown
import androidx.compose.material.icons.automirrored.rounded.VolumeOff
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.Apps
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.relay.app.net.AppVolume
import dev.relay.app.net.Mixer
import dev.relay.app.net.NowPlaying
import dev.relay.app.net.RelayClient
import dev.relay.app.net.Volume
import dev.relay.app.ui.common.rememberHaptics
import dev.relay.proto.MediaAction
import kotlinx.coroutines.delay
import kotlin.math.roundToInt

@Composable
fun MediaScreen(client: RelayClient, volume: Volume?, hapticsOn: Boolean, modifier: Modifier = Modifier) {
    val haptics = rememberHaptics(hapticsOn)
    val nowPlaying by client.nowPlaying.collectAsState()
    val mixer by client.mixer.collectAsState()
    val mixerIcons by client.mixerIcons.collectAsState()

    DisposableEffect(client) {
        client.watchMedia(true)
        onDispose { client.watchMedia(false) }
    }

    Column(
        modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 20.dp, vertical = 16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        NowPlayingCard(nowPlaying)
        Spacer(Modifier.height(20.dp))
        Transport(
            playing = nowPlaying?.playing,
            onPrevious = { haptics.click(); client.media(MediaAction.MEDIA_PREVIOUS) },
            onPlayPause = { haptics.heavy(); client.media(MediaAction.MEDIA_PLAY_PAUSE) },
            onNext = { haptics.click(); client.media(MediaAction.MEDIA_NEXT) },
        )
        Spacer(Modifier.height(28.dp))
        SystemVolume(
            volume = volume,
            onLevel = { client.setVolume(it) },
            onStep = { haptics.tick(); client.stepVolume(it) },
            onMute = { haptics.click(); client.setMuted(it) },
        )
        Spacer(Modifier.height(24.dp))
        AppMixer(mixer, mixerIcons, onChange = { app, level, muted -> client.setAppVolume(app.id, level, muted) }, onMuteTap = { haptics.click() })
        Spacer(Modifier.height(20.dp))
        Text(
            "Your phone's volume buttons control the computer while Relay is open.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(horizontal = 12.dp),
        )
    }
}

@Composable
private fun NowPlayingCard(np: NowPlaying?) {
    Surface(
        color = MaterialTheme.colorScheme.surfaceContainer,
        shape = RoundedCornerShape(28.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(18.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Artwork(np?.artwork, Modifier.widthIn(max = 280.dp).fillMaxWidth().aspectRatio(1f))
            Spacer(Modifier.height(18.dp))
            AnimatedContent(
                targetState = np?.let { Triple(it.title, it.artist, it.album) },
                transitionSpec = { fadeIn() togetherWith fadeOut() },
                label = "track",
            ) { track ->
                Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(
                        track?.first?.ifEmpty { null } ?: "Nothing playing",
                        style = MaterialTheme.typography.titleLarge,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        textAlign = TextAlign.Center,
                    )
                    val sub = listOfNotNull(track?.second?.ifEmpty { null }, track?.third?.ifEmpty { null }).joinToString(" · ")
                    Text(
                        if (track == null) "Start music or a video on the computer" else sub,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        textAlign = TextAlign.Center,
                    )
                }
            }
            if (np != null) {
                if (np.appName.isNotEmpty()) {
                    Spacer(Modifier.height(10.dp))
                    Surface(color = MaterialTheme.colorScheme.secondaryContainer, shape = CircleShape) {
                        Text(
                            np.appName,
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSecondaryContainer,
                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
                        )
                    }
                }
                if (np.durationSecs > 0f) {
                    Spacer(Modifier.height(14.dp))
                    Progress(np)
                }
            }
        }
    }
}

@Composable
private fun Artwork(bitmap: Bitmap?, modifier: Modifier) {
    val shape = RoundedCornerShape(20.dp)
    if (bitmap != null) {
        Image(
            bitmap.asImageBitmap(),
            contentDescription = "Artwork",
            contentScale = ContentScale.Crop,
            modifier = modifier.clip(shape),
        )
    } else {
        Box(modifier.clip(shape).background(MaterialTheme.colorScheme.surfaceContainerHighest), contentAlignment = Alignment.Center) {
            Icon(Icons.Rounded.MusicNote, null, Modifier.size(72.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/** Elapsed / total, advancing locally between updates from the computer. */
@Composable
private fun Progress(np: NowPlaying) {
    var now by remember { mutableLongStateOf(SystemClock.elapsedRealtime()) }
    LaunchedEffect(np) {
        while (np.playing) {
            now = SystemClock.elapsedRealtime()
            delay(500)
        }
        now = SystemClock.elapsedRealtime()
    }
    val elapsed = (np.elapsedSecs + if (np.playing) (now - np.elapsedAt) / 1000f else 0f).coerceIn(0f, np.durationSecs)
    Column(Modifier.fillMaxWidth()) {
        LinearProgressIndicator(
            progress = { elapsed / np.durationSecs },
            modifier = Modifier.fillMaxWidth().height(6.dp).clip(CircleShape),
            drawStopIndicator = {},
        )
        Spacer(Modifier.height(6.dp))
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(clock(elapsed), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(clock(np.durationSecs), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

private fun clock(secs: Float): String {
    val s = secs.toInt()
    return if (s >= 3600) "%d:%02d:%02d".format(s / 3600, s / 60 % 60, s % 60) else "%d:%02d".format(s / 60, s % 60)
}

/** Previous · Play/Pause · Next, sized for blind thumbs. */
@Composable
private fun Transport(playing: Boolean?, onPrevious: () -> Unit, onPlayPause: () -> Unit, onNext: () -> Unit) {
    Row(horizontalArrangement = Arrangement.spacedBy(20.dp), verticalAlignment = Alignment.CenterVertically) {
        FilledTonalIconButton(onClick = onPrevious, modifier = Modifier.size(64.dp), shape = CircleShape) {
            Icon(Icons.Rounded.SkipPrevious, "Previous", Modifier.size(30.dp))
        }
        FilledIconButton(onClick = onPlayPause, modifier = Modifier.size(88.dp), shape = CircleShape) {
            when (playing) {
                true -> Icon(Icons.Rounded.Pause, "Pause", Modifier.size(40.dp))
                false -> Icon(Icons.Rounded.PlayArrow, "Play", Modifier.size(42.dp))
                null -> Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Rounded.PlayArrow, null, Modifier.size(32.dp))
                    Icon(Icons.Rounded.Pause, "Play or pause", Modifier.size(28.dp))
                }
            }
        }
        FilledTonalIconButton(onClick = onNext, modifier = Modifier.size(64.dp), shape = CircleShape) {
            Icon(Icons.Rounded.SkipNext, "Next", Modifier.size(30.dp))
        }
    }
}

@Composable
private fun SystemVolume(volume: Volume?, onLevel: (Float) -> Unit, onStep: (Float) -> Unit, onMute: (Boolean) -> Unit) {
    // While dragging, show the finger's value instead of the computer's echo.
    var dragging by remember { mutableStateOf<Float?>(null) }
    val level = dragging ?: volume?.level ?: 0f
    val muted = volume?.muted == true
    Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = RoundedCornerShape(24.dp), modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(horizontal = 16.dp, vertical = 14.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Computer volume", style = MaterialTheme.typography.titleSmall, modifier = Modifier.weight(1f))
                Text(
                    if (volume == null) "–" else if (muted) "Muted" else "${(level * 100).roundToInt()}",
                    style = MaterialTheme.typography.titleMedium,
                    color = if (muted) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.primary,
                )
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = { onMute(!muted) }, enabled = volume != null) {
                    Icon(if (muted) Icons.AutoMirrored.Rounded.VolumeOff else Icons.AutoMirrored.Rounded.VolumeUp, if (muted) "Unmute" else "Mute")
                }
                @Suppress("DEPRECATION") // the value overload fits a two-way synced level
                Slider(
                    value = level,
                    onValueChange = { dragging = it; onLevel(it) },
                    onValueChangeFinished = { dragging = null },
                    enabled = volume != null,
                    modifier = Modifier.weight(1f),
                )
                Spacer(Modifier.width(4.dp))
                FilledTonalIconButton(onClick = { onStep(-0.0625f) }, enabled = volume != null, modifier = Modifier.size(40.dp)) {
                    Icon(Icons.AutoMirrored.Rounded.VolumeDown, "Volume down", Modifier.size(20.dp))
                }
                Spacer(Modifier.width(6.dp))
                FilledTonalIconButton(onClick = { onStep(0.0625f) }, enabled = volume != null, modifier = Modifier.size(40.dp)) {
                    Icon(Icons.AutoMirrored.Rounded.VolumeUp, "Volume up", Modifier.size(20.dp))
                }
            }
        }
    }
}

@Composable
private fun AppMixer(
    mixer: Mixer?,
    icons: Map<String, Bitmap>,
    onChange: (AppVolume, Float, Boolean) -> Unit,
    onMuteTap: () -> Unit,
) {
    Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = RoundedCornerShape(24.dp), modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(horizontal = 16.dp, vertical = 14.dp)) {
            Text("Apps", style = MaterialTheme.typography.titleSmall)
            when {
                mixer == null -> {
                    // Computers before Relay 0.8 never answer.
                    var slow by remember { mutableStateOf(false) }
                    LaunchedEffect(Unit) { delay(4000); slow = true }
                    Hint(if (slow) "Update Relay on the computer to set the volume of each app." else "Loading…")
                }
                !mixer.supported -> Hint(mixer.message.ifEmpty { "This computer can't set the volume of single apps." })
                else -> {
                    if (mixer.message.isNotEmpty()) {
                        Text(
                            mixer.message,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.error,
                            modifier = Modifier.padding(top = 6.dp),
                        )
                    }
                    if (mixer.apps.isEmpty()) Hint("Apps show up here once they play sound.")
                    mixer.apps.forEach { app ->
                        AppRow(app, icons[app.id], onChange, onMuteTap)
                    }
                }
            }
        }
    }
}

@Composable
private fun Hint(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(top = 8.dp, bottom = 4.dp),
    )
}

@Composable
private fun AppRow(app: AppVolume, icon: Bitmap?, onChange: (AppVolume, Float, Boolean) -> Unit, onMuteTap: () -> Unit) {
    var dragging by remember(app.id) { mutableStateOf<Float?>(null) }
    val level = dragging ?: app.level
    Column(Modifier.fillMaxWidth().padding(top = 12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            if (icon != null) {
                Image(icon.asImageBitmap(), null, Modifier.size(28.dp))
            } else {
                Icon(Icons.Rounded.Apps, null, Modifier.size(28.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Spacer(Modifier.width(10.dp))
            Text(
                app.name,
                style = MaterialTheme.typography.bodyLarge,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
            if (app.playing) {
                Spacer(Modifier.width(6.dp))
                Icon(Icons.Rounded.GraphicEq, "Playing", Modifier.size(16.dp), tint = MaterialTheme.colorScheme.primary)
            }
            Spacer(Modifier.weight(1f))
            Text(
                if (app.muted) "Muted" else "${(level * 100).roundToInt()}",
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = { onMuteTap(); onChange(app, level, !app.muted) }) {
                Icon(
                    if (app.muted) Icons.AutoMirrored.Rounded.VolumeOff else Icons.AutoMirrored.Rounded.VolumeUp,
                    if (app.muted) "Unmute ${app.name}" else "Mute ${app.name}",
                    tint = if (app.muted) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            @Suppress("DEPRECATION")
            Slider(
                value = level,
                onValueChange = { dragging = it; onChange(app, it, false) },
                onValueChangeFinished = { dragging = null },
                modifier = Modifier.weight(1f),
            )
        }
    }
}

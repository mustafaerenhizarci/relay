package dev.relay.app.ui.screen

import android.os.SystemClock
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Monitor
import androidx.compose.material.icons.rounded.ZoomOutMap
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SmallFloatingActionButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import dev.relay.app.data.HostOs
import dev.relay.app.net.RelayClient
import dev.relay.app.ui.common.Haptics
import dev.relay.proto.Button as MouseButton
import dev.relay.proto.ButtonAction
import kotlin.math.max
import kotlin.math.min

private const val TAP_MAX_MS = 220L
private const val LONG_PRESS_MS = 500L
private const val MAX_ZOOM = 5f

/**
 * The computer's screen, live. One finger works like a touchscreen: tap
 * clicks, drag drags, hold right-clicks. Two fingers zoom and pan the
 * picture; when it isn't zoomed, they scroll the computer instead.
 */
@Composable
fun ScreenView(client: RelayClient, os: HostOs, haptics: Haptics, modifier: Modifier = Modifier) {
    var displayId by rememberSaveable { mutableStateOf("") }
    // Enough pixels to zoom in a little, without wasting bandwidth.
    val config = LocalConfiguration.current
    val localDensity = LocalDensity.current
    val maxWidth = with(localDensity) { (max(config.screenWidthDp, config.screenHeightDp).dp.toPx() * 1.25f).toInt() }
        .coerceIn(960, 1920)
    DisposableEffect(client, displayId, maxWidth) {
        client.watchScreen(displayId, maxWidth)
        onDispose { client.watchScreen(null) }
    }
    val status by client.screenStatus.collectAsState()
    val frame by client.screen.collectAsState()

    var zoom by remember { mutableFloatStateOf(1f) }
    var pan by remember { mutableStateOf(Offset.Zero) }
    var box by remember { mutableStateOf(IntSize.Zero) }

    Box(modifier.fillMaxSize().clipToBounds()) {
        val s = status
        val image = frame
        when {
            s != null && !s.permission -> Notice(
                title = "Allow screen sharing on the ${if (os == HostOs.MACOS) "Mac" else "computer"}",
                body = "System Settings → Privacy & Security → Screen & System Audio Recording → turn on Relay, " +
                    "then quit and reopen Relay from the menu bar.",
                onRetry = { client.watchScreen(null); client.watchScreen(displayId, maxWidth) },
            )
            s != null && s.error.isNotEmpty() -> Notice(
                title = "Couldn't show the screen",
                body = s.error,
                onRetry = { client.watchScreen(null); client.watchScreen(displayId, maxWidth) },
            )
            image == null -> CircularProgressIndicator(Modifier.align(Alignment.Center))
            else -> {
                val bitmap = image.bitmap
                val target = image.displayId
                val imageSize = Size(bitmap.width.toFloat(), bitmap.height.toFloat())
                val latestZoom = rememberUpdatedState(zoom)
                val latestPan = rememberUpdatedState(pan)
                Canvas(
                    Modifier
                        .fillMaxSize()
                        .graphicsLayer {
                            scaleX = zoom
                            scaleY = zoom
                            translationX = pan.x
                            translationY = pan.y
                        },
                ) {
                    box = IntSize(size.width.toInt(), size.height.toInt())
                    val fit = fitRect(size, imageSize)
                    drawImage(
                        bitmap.asImageBitmap(),
                        dstOffset = IntOffset(fit.first.x.toInt(), fit.first.y.toInt()),
                        dstSize = IntSize(fit.second.width.toInt(), fit.second.height.toInt()),
                    )
                }
                // Gestures on an untransformed layer, mapped through the zoom.
                Box(
                    Modifier
                        .fillMaxSize()
                        .pointerInput(target, imageSize) {
                            fun toScreen(p: Offset): Offset? {
                                val c = Size(size.width.toFloat(), size.height.toFloat())
                                val z = latestZoom.value
                                val center = Offset(c.width / 2, c.height / 2)
                                val q = (p - center - latestPan.value) / z + center
                                val (origin, shown) = fitRect(c, imageSize)
                                val fx = (q.x - origin.x) / shown.width
                                val fy = (q.y - origin.y) / shown.height
                                return if (fx in 0f..1f && fy in 0f..1f) Offset(fx, fy) else null
                            }
                            val slop = viewConfiguration.touchSlop
                            awaitEachGesture {
                                val down = awaitFirstDown(requireUnconsumed = false)
                                var pointers = 1
                                var travel = 0f
                                var dragging = false
                                var longPressed = false
                                var lastSpread = 0f
                                while (true) {
                                    val waitForHold = pointers == 1 && !dragging && !longPressed && travel < slop
                                    val event = if (waitForHold) {
                                        val left = LONG_PRESS_MS - (SystemClock.uptimeMillis() - down.uptimeMillis)
                                        withTimeoutOrNull(left.coerceAtLeast(1L)) { awaitPointerEvent() }
                                    } else {
                                        awaitPointerEvent()
                                    }
                                    if (event == null) {
                                        // Held still: right-click there.
                                        longPressed = true
                                        toScreen(down.position)?.let { pt ->
                                            haptics.heavy()
                                            client.pointerTo(target, pt.x, pt.y)
                                            client.button(MouseButton.BUTTON_RIGHT, ButtonAction.BUTTON_ACTION_CLICK)
                                        }
                                        continue
                                    }
                                    val pressed = event.changes.filter { it.pressed }
                                    if (pressed.isEmpty()) break
                                    pointers = max(pointers, pressed.size)
                                    if (pressed.size >= 2) {
                                        if (dragging) {
                                            client.button(MouseButton.BUTTON_LEFT, ButtonAction.BUTTON_ACTION_UP)
                                            dragging = false
                                        }
                                        val a = pressed[0].position
                                        val b = pressed[1].position
                                        val spread = (a - b).getDistance()
                                        val move = (pressed[0].positionChange() + pressed[1].positionChange()) / 2f
                                        if (lastSpread > 0f) {
                                            val newZoom = (zoom * spread / lastSpread).coerceIn(1f, MAX_ZOOM)
                                            zoom = newZoom
                                        }
                                        lastSpread = spread
                                        if (zoom > 1.01f) {
                                            val limitX = box.width * (zoom - 1) / 2
                                            val limitY = box.height * (zoom - 1) / 2
                                            pan = Offset(
                                                (pan.x + move.x).coerceIn(-limitX, limitX),
                                                (pan.y + move.y).coerceIn(-limitY, limitY),
                                            )
                                        } else {
                                            pan = Offset.Zero
                                            if (move != Offset.Zero) client.scroll(move.x * 1.5f / density, move.y * 1.5f / density)
                                        }
                                    } else if (pointers == 1 && !longPressed) {
                                        val c = pressed[0]
                                        travel += c.positionChange().getDistance()
                                        if (!dragging && travel > slop) {
                                            // Start the drag where the finger first touched.
                                            toScreen(down.position)?.let { start ->
                                                client.pointerTo(target, start.x, start.y)
                                                client.button(MouseButton.BUTTON_LEFT, ButtonAction.BUTTON_ACTION_DOWN)
                                                haptics.tick()
                                                dragging = true
                                            }
                                        }
                                        if (dragging) toScreen(c.position)?.let { client.pointerTo(target, it.x, it.y) }
                                    }
                                    event.changes.forEach { it.consume() }
                                }
                                when {
                                    dragging -> client.button(MouseButton.BUTTON_LEFT, ButtonAction.BUTTON_ACTION_UP)
                                    pointers == 1 && !longPressed && travel < slop &&
                                        SystemClock.uptimeMillis() - down.uptimeMillis < LONG_PRESS_MS + TAP_MAX_MS ->
                                        toScreen(down.position)?.let { pt ->
                                            haptics.click()
                                            client.pointerTo(target, pt.x, pt.y)
                                            client.button(MouseButton.BUTTON_LEFT, ButtonAction.BUTTON_ACTION_CLICK)
                                        }
                                }
                            }
                        },
                )
                if (zoom > 1.01f) {
                    SmallFloatingActionButton(
                        onClick = { zoom = 1f; pan = Offset.Zero },
                        modifier = Modifier.align(Alignment.BottomEnd).padding(12.dp),
                    ) { Icon(Icons.Rounded.ZoomOutMap, "Fit to screen") }
                }
            }
        }

        // Screen picker when several are connected.
        val displays = s?.displays.orEmpty()
        if (displays.size > 1) {
            Row(
                Modifier.align(Alignment.TopCenter).padding(8.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                displays.forEach { d ->
                    FilterChip(
                        selected = d.id == s?.displayId,
                        onClick = {
                            haptics.tick()
                            zoom = 1f
                            pan = Offset.Zero
                            displayId = d.id
                        },
                        label = { Text(d.name) },
                        leadingIcon = { Icon(Icons.Rounded.Monitor, null) },
                    )
                }
            }
        }
    }
}

/** Where an image of [image] size sits when fitted into [box]: origin and size. */
private fun fitRect(box: Size, image: Size): Pair<Offset, Size> {
    if (image.width <= 0f || image.height <= 0f) return Offset.Zero to box
    val scale = min(box.width / image.width, box.height / image.height)
    val shown = Size(image.width * scale, image.height * scale)
    return Offset((box.width - shown.width) / 2, (box.height - shown.height) / 2) to shown
}

@Composable
private fun Notice(title: String, body: String, onRetry: () -> Unit) {
    Column(
        Modifier.fillMaxSize().padding(28.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(title, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
        Text(
            body,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
        Button(onClick = onRetry, shape = RoundedCornerShape(14.dp)) { Text("Try again") }
    }
}

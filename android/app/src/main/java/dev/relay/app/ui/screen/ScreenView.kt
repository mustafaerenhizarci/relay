package dev.relay.app.ui.screen

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.ActivityInfo
import android.os.SystemClock
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Fullscreen
import androidx.compose.material.icons.rounded.FullscreenExit
import androidx.compose.material.icons.rounded.Keyboard
import androidx.compose.material.icons.rounded.KeyboardHide
import androidx.compose.material.icons.rounded.Monitor
import androidx.compose.material.icons.rounded.Mouse
import androidx.compose.material.icons.rounded.TouchApp
import androidx.compose.material.icons.rounded.ZoomOutMap
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import dev.relay.app.data.HostOs
import dev.relay.app.net.RelayClient
import dev.relay.app.net.ScreenStatus
import dev.relay.app.ui.common.Haptics
import dev.relay.app.ui.touchpad.KeyboardBar
import dev.relay.proto.Button as MouseButton
import dev.relay.proto.ButtonAction
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

private const val HOLD_MS = 450L
private const val MULTI_TAP_MS = 300L
private const val DOUBLE_TAP_MS = 450L
private const val MAX_ZOOM = 6f
/** Cursor travel per finger travel, relative to the picture as shown. */
private const val POINTER_GAIN = 1.3f
private const val SCROLL_GAIN = 2f

/** How a finger on the picture controls the computer. */
enum class ScreenMode {
    /** Like a trackpad over the picture: the finger moves a cursor, a tap clicks under it. */
    POINTER,

    /** Like a touchscreen: a tap clicks right where it lands. */
    TOUCH,
}

/**
 * The computer's screen, live, inline or full screen.
 *
 * Pointer mode (default) is for precise clicks: drag anywhere to move the
 * cursor ring, tap to click under it, double-tap to double-click, hold to
 * right-click, hold and move to drag. Touch mode clicks where you tap. In
 * both, two fingers pinch to zoom (around the fingers), pan when zoomed,
 * and scroll the computer when not.
 */
@Composable
fun ScreenView(client: RelayClient, os: HostOs, haptics: Haptics, modifier: Modifier = Modifier) {
    var displayId by rememberSaveable { mutableStateOf("") }
    var modeName by rememberSaveable { mutableStateOf(ScreenMode.POINTER.name) }
    val mode = ScreenMode.valueOf(modeName)
    var fullscreen by rememberSaveable { mutableStateOf(false) }

    // Enough pixels to zoom in a little, without wasting bandwidth.
    val config = LocalConfiguration.current
    val localDensity = LocalDensity.current
    val maxWidth = with(localDensity) { (max(config.screenWidthDp, config.screenHeightDp).dp.toPx() * 1.25f).toInt() }
        .coerceIn(960, 1920)
    DisposableEffect(client, displayId, maxWidth) {
        client.watchScreen(displayId, maxWidth, fps = 15)
        onDispose { client.watchScreen(null) }
    }
    val status by client.screenStatus.collectAsState()
    val frame by client.screen.collectAsState()
    val viewport = remember { Viewport() }
    val target = frame?.displayId ?: status?.displayId.orEmpty()
    LaunchedEffect(target) { viewport.cursor = Offset(0.5f, 0.5f) }

    val retry = { client.watchScreen(null); client.watchScreen(displayId, maxWidth, fps = 15) }
    val content: @Composable (Boolean) -> Unit = { full ->
        ScreenContent(
            client = client,
            os = os,
            haptics = haptics,
            status = status,
            frame = frame,
            viewport = viewport,
            mode = mode,
            fullscreen = full,
            onMode = { haptics.tick(); modeName = it.name },
            onFullscreen = { haptics.tick(); viewport.reset(); fullscreen = it },
            onDisplay = { haptics.tick(); viewport.reset(); displayId = it },
            onRetry = retry,
        )
    }

    Box(modifier.fillMaxSize().clipToBounds()) {
        if (!fullscreen) content(false)
        else Text(
            "Showing full screen",
            color = Color.White.copy(alpha = 0.7f),
            modifier = Modifier.align(Alignment.Center),
        )
    }

    if (fullscreen) {
        // Landscape for wide screens while full screen; back to normal after.
        val activity = LocalContext.current.findActivity()
        val wide = frame?.let { it.bitmap.width > it.bitmap.height } ?: true
        DisposableEffect(activity, wide) {
            val before = activity?.requestedOrientation
            activity?.requestedOrientation =
                if (wide) ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE else ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT
            onDispose { if (before != null) activity.requestedOrientation = before }
        }
        Dialog(
            onDismissRequest = { viewport.reset(); fullscreen = false },
            properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
        ) {
            val window = (LocalView.current.parent as? DialogWindowProvider)?.window
            DisposableEffect(window) {
                window?.let {
                    WindowCompat.getInsetsController(it, it.decorView).apply {
                        hide(WindowInsetsCompat.Type.systemBars())
                        systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                    }
                }
                onDispose {}
            }
            Box(Modifier.fillMaxSize().background(Color.Black)) { content(true) }
        }
    }
}

@Composable
private fun ScreenContent(
    client: RelayClient,
    os: HostOs,
    haptics: Haptics,
    status: ScreenStatus?,
    frame: dev.relay.app.net.ScreenImage?,
    viewport: Viewport,
    mode: ScreenMode,
    fullscreen: Boolean,
    onMode: (ScreenMode) -> Unit,
    onFullscreen: (Boolean) -> Unit,
    onDisplay: (String) -> Unit,
    onRetry: () -> Unit,
) {
    var keyboardOpen by rememberSaveable { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().then(if (fullscreen) Modifier.imePadding() else Modifier)) {
        Box(Modifier.weight(1f).fillMaxWidth().clipToBounds()) {
            when {
                status != null && !status.permission -> Notice(
                    title = "Allow screen sharing on the ${if (os == HostOs.MACOS) "Mac" else "computer"}",
                    body = "System Settings → Privacy & Security → Screen & System Audio Recording → turn on Relay, " +
                        "then quit and reopen Relay from the menu bar.",
                    onRetry = onRetry,
                )
                status != null && status.error.isNotEmpty() -> Notice(
                    title = "Couldn't show the screen",
                    body = status.error,
                    onRetry = onRetry,
                )
                frame == null -> CircularProgressIndicator(Modifier.align(Alignment.Center))
                else -> Picture(client, haptics, frame, viewport, mode)
            }

            // Screens to pick from, top left.
            val displays = status?.displays.orEmpty()
            if (displays.size > 1) {
                Row(
                    Modifier
                        .align(Alignment.TopStart)
                        .padding(8.dp)
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    displays.forEach { d ->
                        FilterChip(
                            selected = d.id == status?.displayId,
                            onClick = { onDisplay(d.id) },
                            label = { Text(d.name) },
                            leadingIcon = { Icon(Icons.Rounded.Monitor, null) },
                            colors = FilterChipDefaults.filterChipColors(
                                containerColor = Color.Black.copy(alpha = 0.55f),
                                labelColor = Color.White,
                                iconColor = Color.White,
                            ),
                        )
                    }
                }
            }

            // Controls, bottom right: mode, fit, keyboard (full screen), full screen.
            Surface(
                color = Color.Black.copy(alpha = 0.55f),
                contentColor = Color.White,
                shape = RoundedCornerShape(50),
                modifier = Modifier.align(Alignment.BottomEnd).padding(10.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    if (viewport.zoom > 1.01f) {
                        ControlButton(Icons.Rounded.ZoomOutMap, "Fit to screen") { viewport.reset() }
                    }
                    if (mode == ScreenMode.POINTER) {
                        ControlButton(Icons.Rounded.Mouse, "Pointer mode: tap for touch mode") { onMode(ScreenMode.TOUCH) }
                    } else {
                        ControlButton(Icons.Rounded.TouchApp, "Touch mode: tap for pointer mode") { onMode(ScreenMode.POINTER) }
                    }
                    if (fullscreen) {
                        ControlButton(
                            if (keyboardOpen) Icons.Rounded.KeyboardHide else Icons.Rounded.Keyboard,
                            "Keyboard",
                        ) { haptics.tick(); keyboardOpen = !keyboardOpen }
                        ControlButton(Icons.Rounded.FullscreenExit, "Exit full screen") { onFullscreen(false) }
                    } else {
                        ControlButton(Icons.Rounded.Fullscreen, "Full screen") { onFullscreen(true) }
                    }
                }
            }
        }
        if (fullscreen) {
            Surface(color = MaterialTheme.colorScheme.surface) {
                KeyboardBar(client, os, keyboardOpen, haptics)
            }
        }
    }
}

@Composable
private fun ControlButton(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, onClick: () -> Unit) {
    IconButton(onClick = onClick, modifier = Modifier.size(44.dp)) { Icon(icon, label) }
}

@Composable
private fun Picture(
    client: RelayClient,
    haptics: Haptics,
    frame: dev.relay.app.net.ScreenImage,
    viewport: Viewport,
    mode: ScreenMode,
) {
    val bitmap = frame.bitmap
    viewport.image = Size(bitmap.width.toFloat(), bitmap.height.toFloat())
    Box(Modifier.fillMaxSize().onSizeChanged { viewport.box = it.toSize() }) {
        Canvas(
            Modifier
                .fillMaxSize()
                .graphicsLayer {
                    scaleX = viewport.zoom
                    scaleY = viewport.zoom
                    translationX = viewport.pan.x
                    translationY = viewport.pan.y
                },
        ) {
            val (origin, shown) = fitRect(size, viewport.image)
            drawImage(
                bitmap.asImageBitmap(),
                dstOffset = IntOffset(origin.x.toInt(), origin.y.toInt()),
                dstSize = IntSize(shown.width.toInt(), shown.height.toInt()),
            )
        }
        if (mode == ScreenMode.POINTER) {
            // Where a tap will click: drawn here, so it never lags behind.
            Canvas(Modifier.fillMaxSize()) {
                val at = viewport.toView(viewport.cursor)
                val r = 11.dp.toPx()
                drawCircle(Color.Black.copy(alpha = 0.45f), r, at, style = Stroke(4.dp.toPx()))
                drawCircle(Color.White, r, at, style = Stroke(2.dp.toPx()))
                drawCircle(Color.White, 2.dp.toPx(), at)
            }
        }
        Box(Modifier.fillMaxSize().screenGestures(viewport, mode, frame.displayId, client, haptics))
    }
}

/** Zoom, pan and the pointer-mode cursor, shared by the picture and its gestures. */
@Stable
private class Viewport {
    var zoom by mutableFloatStateOf(1f)
    var pan by mutableStateOf(Offset.Zero)
    var box by mutableStateOf(Size.Zero)
    var image = Size.Zero

    /** Pointer-mode cursor, as fractions of the computer's screen. */
    var cursor by mutableStateOf(Offset(0.5f, 0.5f))

    fun reset() {
        zoom = 1f
        pan = Offset.Zero
    }

    private val center get() = Offset(box.width / 2, box.height / 2)

    /** A point on the view to fractions of the computer's screen, if on the picture. */
    fun toFraction(p: Offset): Offset? {
        val q = (p - center - pan) / zoom + center
        val (origin, shown) = fitRect(box, image)
        if (shown.width <= 0f || shown.height <= 0f) return null
        val f = Offset((q.x - origin.x) / shown.width, (q.y - origin.y) / shown.height)
        return if (f.x in 0f..1f && f.y in 0f..1f) f else null
    }

    fun toView(f: Offset): Offset {
        val (origin, shown) = fitRect(box, image)
        val q = Offset(origin.x + f.x * shown.width, origin.y + f.y * shown.height)
        return (q - center) * zoom + center + pan
    }

    /** Moves the cursor by a finger movement on the view. */
    fun moveCursor(d: Offset) {
        val (_, shown) = fitRect(box, image)
        if (shown.width <= 0f || shown.height <= 0f) return
        val c = cursor + Offset(d.x / (shown.width * zoom), d.y / (shown.height * zoom)) * POINTER_GAIN
        cursor = Offset(c.x.coerceIn(0f, 1f), c.y.coerceIn(0f, 1f))
        keepVisible(cursor)
    }

    /** Zooms by [factor], keeping the point under [focus] in place. */
    fun zoomAround(focus: Offset, factor: Float) {
        val q = (focus - center - pan) / zoom
        zoom = (zoom * factor).coerceIn(1f, MAX_ZOOM)
        pan = focus - center - q * zoom
        clampPan()
    }

    fun panBy(d: Offset) {
        pan += d
        clampPan()
    }

    private fun clampPan() {
        val lx = box.width * (zoom - 1) / 2
        val ly = box.height * (zoom - 1) / 2
        pan = Offset(pan.x.coerceIn(-lx, lx), pan.y.coerceIn(-ly, ly))
    }

    /** When zoomed, pans so the cursor stays away from the edges. */
    private fun keepVisible(f: Offset) {
        if (zoom <= 1.01f) return
        val v = toView(f)
        val m = min(box.width, box.height) * 0.12f
        val dx = when {
            v.x < m -> m - v.x
            v.x > box.width - m -> box.width - m - v.x
            else -> 0f
        }
        val dy = when {
            v.y < m -> m - v.y
            v.y > box.height - m -> box.height - m - v.y
            else -> 0f
        }
        if (dx != 0f || dy != 0f) panBy(Offset(dx, dy))
    }
}

private enum class TwoFinger { ZOOM, PAN, SCROLL }

private fun Modifier.screenGestures(
    vp: Viewport,
    mode: ScreenMode,
    target: String,
    client: RelayClient,
    haptics: Haptics,
): Modifier = pointerInput(mode, target) {
    val slop = max(viewConfiguration.touchSlop, 10.dp.toPx())
    // Touch mode: a quick second tap near the first clicks the same spot,
    // so the computer sees a double click despite finger wobble.
    var lastTapAt = 0L
    var lastTapPos = Offset.Zero
    var lastTapPoint: Offset? = null

    fun pointTo(f: Offset) = client.pointerTo(target, f.x, f.y)

    awaitEachGesture {
        val down = awaitFirstDown(requireUnconsumed = false)
        var pointers = 1
        var travel = 0f
        var held = false
        var dragging = false
        var twoFinger: TwoFinger? = null
        var spreadChange = 0f
        var centroidTravel = 0f
        while (true) {
            val waitForHold = pointers == 1 && !held && !dragging && travel < slop
            val event = if (waitForHold) {
                val left = HOLD_MS - (SystemClock.uptimeMillis() - down.uptimeMillis)
                withTimeoutOrNull(left.coerceAtLeast(1L)) { awaitPointerEvent() }
            } else {
                awaitPointerEvent()
            }
            if (event == null) {
                held = true
                haptics.heavy()
                if (mode == ScreenMode.TOUCH) {
                    // Touch mode: holding right-clicks there.
                    vp.toFraction(down.position)?.let {
                        pointTo(it)
                        client.button(MouseButton.BUTTON_RIGHT, ButtonAction.BUTTON_ACTION_CLICK)
                    }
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
                val a = pressed[0]
                val b = pressed[1]
                val spread = (a.position - b.position).getDistance()
                val prevSpread = (a.previousPosition - b.previousPosition).getDistance()
                val focus = (a.position + b.position) / 2f
                val move = (a.positionChange() + b.positionChange()) / 2f
                if (twoFinger == null) {
                    // Decide once per gesture, so scrolling never zooms by accident.
                    spreadChange += abs(spread - prevSpread)
                    centroidTravel += move.getDistance()
                    twoFinger = when {
                        spreadChange > 28.dp.toPx() -> TwoFinger.ZOOM
                        centroidTravel > slop -> if (vp.zoom > 1.01f) TwoFinger.PAN else TwoFinger.SCROLL
                        else -> null
                    }
                }
                when (twoFinger) {
                    TwoFinger.ZOOM -> {
                        if (prevSpread > 0f) vp.zoomAround(focus, spread / prevSpread)
                        vp.panBy(move)
                    }
                    TwoFinger.PAN -> vp.panBy(move)
                    TwoFinger.SCROLL -> if (move != Offset.Zero) {
                        client.scroll(move.x * SCROLL_GAIN / density, move.y * SCROLL_GAIN / density)
                    }
                    null -> {}
                }
            } else if (pointers == 1) {
                val c = pressed[0]
                val d = c.positionChange()
                travel += d.getDistance()
                when (mode) {
                    ScreenMode.POINTER -> if (travel >= slop || dragging) {
                        if (held && !dragging) {
                            // Held, then moved: drag from the cursor.
                            pointTo(vp.cursor)
                            client.button(MouseButton.BUTTON_LEFT, ButtonAction.BUTTON_ACTION_DRAG_DOWN)
                            haptics.tick()
                            dragging = true
                        }
                        vp.moveCursor(d)
                        pointTo(vp.cursor)
                    }
                    ScreenMode.TOUCH -> if (!held && (travel >= slop || dragging)) {
                        if (!dragging) {
                            val start = vp.toFraction(down.position)
                            if (start != null) {
                                pointTo(start)
                                client.button(MouseButton.BUTTON_LEFT, ButtonAction.BUTTON_ACTION_DRAG_DOWN)
                                haptics.tick()
                                dragging = true
                            }
                        }
                        if (dragging) vp.toFraction(c.position)?.let { pointTo(it) }
                    }
                }
            }
            event.changes.forEach { it.consume() }
        }

        val now = SystemClock.uptimeMillis()
        when {
            dragging -> client.button(MouseButton.BUTTON_LEFT, ButtonAction.BUTTON_ACTION_UP)
            pointers >= 2 -> if (twoFinger == null && now - down.uptimeMillis < MULTI_TAP_MS) {
                // Two-finger tap: right click.
                haptics.heavy()
                if (mode == ScreenMode.POINTER) pointTo(vp.cursor)
                client.button(MouseButton.BUTTON_RIGHT, ButtonAction.BUTTON_ACTION_CLICK)
            }
            travel >= slop -> {}
            mode == ScreenMode.POINTER -> {
                pointTo(vp.cursor)
                if (held) {
                    client.button(MouseButton.BUTTON_RIGHT, ButtonAction.BUTTON_ACTION_CLICK)
                } else {
                    haptics.click()
                    client.button(MouseButton.BUTTON_LEFT, ButtonAction.BUTTON_ACTION_CLICK)
                }
            }
            !held -> {
                var f = vp.toFraction(down.position)
                val last = lastTapPoint
                if (last != null && now - lastTapAt < DOUBLE_TAP_MS &&
                    (down.position - lastTapPos).getDistance() < 32.dp.toPx()
                ) {
                    f = last
                }
                if (f != null) {
                    haptics.click()
                    pointTo(f)
                    client.button(MouseButton.BUTTON_LEFT, ButtonAction.BUTTON_ACTION_CLICK)
                    lastTapPoint = f
                    lastTapAt = now
                    lastTapPos = down.position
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

private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}

@Composable
private fun Notice(title: String, body: String, onRetry: () -> Unit) {
    Column(
        Modifier.fillMaxSize().padding(28.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(title, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center, color = Color.White)
        Text(
            body,
            style = MaterialTheme.typography.bodySmall,
            color = Color.White.copy(alpha = 0.75f),
            textAlign = TextAlign.Center,
        )
        Button(onClick = onRetry, shape = RoundedCornerShape(14.dp)) { Text("Try again") }
    }
}

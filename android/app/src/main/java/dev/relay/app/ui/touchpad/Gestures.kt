package dev.relay.app.ui.touchpad

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.unit.dp
import dev.relay.app.data.TouchSettings
import dev.relay.proto.Button
import kotlinx.coroutines.Job
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.max
import kotlin.math.pow

/** Pointer gain: computer points per dp of finger travel, before acceleration. */
private const val BASE_GAIN = 1.6f
/** Scroll pixels per dp of two-finger travel. */
private const val SCROLL_GAIN = 2.2f
/** Longest one-finger tap (resting longer does nothing, like a trackpad). */
private const val TAP_MAX_MS = 400L
/** Longest two- or three-finger tap. */
private const val MULTI_TAP_MAX_MS = 300L
/** A finger may wobble this much (dp) and still count as a tap. */
private const val TAP_SLOP_DP = 10f
/** After a tap, touching again within this (and moving) drags. */
private const val DOUBLE_TAP_MS = 300L
/** While dragging, lifting and touching again within this keeps dragging. */
private const val DRAG_LOCK_MS = 500L
/** Three-finger travel (dp) that triggers a swipe. */
private const val SWIPE_DP = 56f
/** A haptic detent every this many dp of scrolling. */
private const val SCROLL_DETENT_DP = 36f
/** Inertial scrolling: start above this finger speed (dp/s), slow down at this rate (1/s). */
private const val FLING_MIN_DP_S = 250f
private const val FLING_FRICTION = 3.2f

enum class Gesture { SWIPE_UP, SWIPE_DOWN, SWIPE_LEFT, SWIPE_RIGHT }

interface TouchpadActions {
    fun move(dx: Float, dy: Float)
    fun scroll(dx: Float, dy: Float)
    fun click(button: Button)
    fun dragStart()
    fun dragEnd()
    fun gesture(gesture: Gesture)
    fun scrollDetent()
}

/**
 * Pointer acceleration like a laptop trackpad: slow movements are precise,
 * fast flicks cross the screen. [speed] is the finger speed in dp per ms, so
 * the feel doesn't depend on the phone's touch sampling rate.
 */
private fun acceleration(speed: Float): Float = (0.6f + 1.6f * speed.pow(0.8f)).coerceIn(0.6f, 3.6f)

/**
 * MacBook-style trackpad (tap to click on, no pinch):
 * - one finger moves the pointer, a tap clicks, quick taps double-click
 * - two fingers scroll, with inertia after a flick; a two-finger tap right-clicks
 * - three fingers swipe (Mission Control / desktops); a three-finger tap middle-clicks
 * - tap, then touch again and move: drag; lifting and touching again
 *   quickly keeps dragging. Resting a finger does nothing.
 */
fun Modifier.touchpadGestures(settings: TouchSettings, actions: TouchpadActions): Modifier =
    pointerInput(settings) {
        val moveSlop = viewConfiguration.touchSlop
        val tapSlop = max(moveSlop, TAP_SLOP_DP.dp.toPx())
        val scrollSign = if (settings.naturalScroll) 1f else -1f
        fun scrollBy(px: Offset) = actions.scroll(
            scrollSign * px.x / density * SCROLL_GAIN,
            scrollSign * px.y / density * SCROLL_GAIN,
        )

        var lastTapUp = 0L
        var lastTapPos = Offset.Zero
        var fling: Job? = null

        coroutineScope {
            awaitEachGesture {
                val down = awaitFirstDown(requireUnconsumed = false)
                // Touching the pad stops inertial scrolling, like a trackpad;
                // that touch is not a click.
                val stoppedFling = fling?.isActive == true
                fling?.cancel()
                // Right after a tap, moving drags; lifting is another click
                // (the computer turns quick clicks into a double click).
                val afterTap = down.uptimeMillis - lastTapUp < DOUBLE_TAP_MS &&
                    (down.position - lastTapPos).getDistance() < 48.dp.toPx()
                var dragging = false

                var maxPointers = 1
                var travel = 0f
                var upTime = down.uptimeMillis
                var lastMoveAt = down.uptimeMillis
                var speed = 0f
                var pending = Offset.Zero
                var scrolled = false
                var scrollSinceDetent = 0f
                val scrollVelocity = VelocityTracker()
                var scrollPos = Offset.Zero
                var flingVelocity = Offset.Zero
                var swipe = Offset.Zero
                var swiped = false

                gesture@ while (true) {
                    val event = awaitPointerEvent()
                    val pressed = event.changes.filter { it.pressed }
                    // Fingers rarely lift together: keep the speed from the
                    // moment the two-finger scroll ended.
                    if (scrolled && pressed.size < 2 && flingVelocity == Offset.Zero) {
                        flingVelocity = scrollVelocity.calculateVelocity().let { Offset(it.x, it.y) }
                    }
                    maxPointers = max(maxPointers, pressed.size)
                    event.changes.firstOrNull()?.let { upTime = it.uptimeMillis }
                    if (pressed.isEmpty()) {
                        event.changes.forEach { it.consume() }
                        if (dragging) {
                            // Drag lock: touch again quickly to carry on (long drags).
                            val again = withTimeoutOrNull(DRAG_LOCK_MS) { awaitFirstDown(requireUnconsumed = false) }
                            if (again != null) {
                                maxPointers = 1
                                lastMoveAt = again.uptimeMillis
                                continue@gesture
                            }
                        }
                        break
                    }
                    when {
                        pressed.size == 1 && (maxPointers == 1 || dragging) -> {
                            val c = pressed[0]
                            val d = c.positionChange()
                            travel += d.getDistance()
                            if (afterTap && !dragging && travel >= moveSlop) {
                                dragging = true
                                actions.dragStart()
                            }
                            // Hold back the first few pixels (a tap's wobble),
                            // then send them along with the movement.
                            pending += d
                            val dt = (c.uptimeMillis - lastMoveAt).coerceAtLeast(1L)
                            lastMoveAt = c.uptimeMillis
                            if (d != Offset.Zero) speed = 0.6f * speed + 0.4f * (d.getDistance() / density / dt)
                            if (pending != Offset.Zero && (travel >= moveSlop || dragging)) {
                                val gain = BASE_GAIN * settings.pointerSpeed * acceleration(speed)
                                actions.move(pending.x / density * gain, pending.y / density * gain)
                                pending = Offset.Zero
                            }
                        }
                        pressed.size == 2 && maxPointers == 2 -> {
                            val d = centroidChange(pressed)
                            travel += d.getDistance()
                            scrollPos += d
                            scrollVelocity.addPosition(pressed[0].uptimeMillis, scrollPos)
                            if (travel > moveSlop && d != Offset.Zero) {
                                scrolled = true
                                scrollBy(d)
                                scrollSinceDetent += d.getDistance() / density
                                if (scrollSinceDetent > SCROLL_DETENT_DP) {
                                    scrollSinceDetent = 0f
                                    actions.scrollDetent()
                                }
                            }
                        }
                        pressed.size >= 3 -> {
                            val d = centroidChange(pressed)
                            travel += d.getDistance()
                            swipe += d
                            if (!swiped && swipe.getDistance() > SWIPE_DP * density) {
                                swiped = true
                                actions.gesture(
                                    if (abs(swipe.x) > abs(swipe.y)) {
                                        if (swipe.x > 0) Gesture.SWIPE_RIGHT else Gesture.SWIPE_LEFT
                                    } else {
                                        if (swipe.y > 0) Gesture.SWIPE_DOWN else Gesture.SWIPE_UP
                                    },
                                )
                            }
                        }
                    }
                    event.changes.forEach { it.consume() }
                }

                if (dragging) {
                    actions.dragEnd()
                    lastTapUp = 0L
                    return@awaitEachGesture
                }
                // A two-finger tap may wobble a little and still right-click.
                if (scrolled && travel >= tapSlop) {
                    lastTapUp = 0L
                    val v = flingVelocity
                    if (v.getDistance() / density > FLING_MIN_DP_S) {
                        fling = launch {
                            // Inertia: keep scrolling, slowing down smoothly.
                            var vel = v
                            var last = System.nanoTime()
                            while (isActive && vel.getDistance() / density > 30f) {
                                delay(16)
                                val now = System.nanoTime()
                                val dt = (now - last) / 1e9f
                                last = now
                                scrollBy(vel * dt)
                                vel *= exp(-FLING_FRICTION * dt)
                            }
                        }
                    }
                    return@awaitEachGesture
                }
                val tapLimit = if (maxPointers == 1) TAP_MAX_MS else MULTI_TAP_MAX_MS
                val isTap = !stoppedFling && travel < tapSlop && upTime - down.uptimeMillis < tapLimit
                if (isTap) {
                    when (maxPointers) {
                        1 -> {
                            actions.click(Button.BUTTON_LEFT)
                            lastTapUp = upTime
                            lastTapPos = down.position
                        }
                        2 -> actions.click(Button.BUTTON_RIGHT)
                        else -> actions.click(Button.BUTTON_MIDDLE)
                    }
                } else {
                    lastTapUp = 0L
                }
            }
        }
    }

private fun centroidChange(pressed: List<PointerInputChange>): Offset {
    var sx = 0f
    var sy = 0f
    pressed.forEach { val c = it.positionChange(); sx += c.x; sy += c.y }
    return Offset(sx / pressed.size, sy / pressed.size)
}

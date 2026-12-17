package dev.relay.app.ui.touchpad

import android.os.SystemClock
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.unit.dp
import dev.relay.app.data.TouchSettings
import dev.relay.proto.Button
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/** Pointer gain: computer points per dp of finger travel at slow speed. */
private const val BASE_GAIN = 1.6f
/** Extra gain per dp/frame of finger speed (pointer acceleration). */
private const val ACCELERATION = 0.04f
private const val MAX_ACCEL = 4f
/** Scroll pixels per dp of two-finger travel. */
private const val SCROLL_GAIN = 2.2f
/** Longest multi-finger tap (one-finger taps last until the hold starts a drag). */
private const val TAP_MAX_MS = 300L
/** A finger may wobble this much (dp) and still count as a tap. */
private const val TAP_SLOP_DP = 10f
/** Holding one finger still this long starts a drag. */
private const val HOLD_TO_DRAG_MS = 450L
/** While dragging, lifting the finger and putting it back within this keeps dragging. */
private const val DRAG_LOCK_MS = 550L
private const val DOUBLE_TAP_MS = 300L
/** Three-finger travel (dp) that triggers a swipe. */
private const val SWIPE_DP = 56f
/** A haptic detent every this many dp of scrolling. */
private const val SCROLL_DETENT_DP = 36f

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
 * Laptop-trackpad gestures:
 * - one finger moves the pointer (with acceleration), a quick tap clicks
 * - two fingers scroll; a two-finger tap right-clicks
 * - three fingers swipe (app switcher / desktops); a three-finger tap middle-clicks
 * - hold still (or double-tap and hold), then move, drags; lift and touch
 *   again quickly to keep dragging (drag lock), otherwise lifting drops
 */
fun Modifier.touchpadGestures(settings: TouchSettings, actions: TouchpadActions): Modifier =
    pointerInput(settings) {
        val slop = max(viewConfiguration.touchSlop, TAP_SLOP_DP.dp.toPx())
        var lastTapUp = 0L
        var lastTapPos = Offset.Zero
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false)
            // Right after a tap: moving drags, lifting is another click (the
            // computer turns quick clicks into a double click).
            val afterTap = down.uptimeMillis - lastTapUp < DOUBLE_TAP_MS &&
                (down.position - lastTapPos).getDistance() < 48.dp.toPx()
            var dragging = false

            var maxPointers = 1
            var travel = 0f
            var upTime = down.uptimeMillis
            var scrollSinceDetent = 0f
            var swipe = Offset.Zero
            var swiped = false
            var held = Offset.Zero
            gesture@ while (true) {
                // One finger resting still: once it's held long enough, drag.
                val waitingForHold = !dragging && maxPointers == 1 && travel < slop
                val event = if (waitingForHold) {
                    val left = HOLD_TO_DRAG_MS - (SystemClock.uptimeMillis() - down.uptimeMillis)
                    withTimeoutOrNull(left.coerceAtLeast(1L)) { awaitPointerEvent() } ?: run {
                        dragging = true
                        actions.dragStart()
                        continue@gesture
                    }
                } else {
                    awaitPointerEvent()
                }
                val pressed = event.changes.filter { it.pressed }
                maxPointers = max(maxPointers, pressed.size)
                event.changes.firstOrNull()?.let { upTime = it.uptimeMillis }
                if (pressed.isEmpty()) {
                    event.changes.forEach { it.consume() }
                    if (dragging) {
                        // Drag lock: touch again quickly to carry on (long drags).
                        val again = withTimeoutOrNull(DRAG_LOCK_MS) { awaitFirstDown(requireUnconsumed = false) }
                        if (again != null) {
                            maxPointers = 1
                            continue@gesture
                        }
                    }
                    break
                }
                when {
                    pressed.size == 1 && (maxPointers == 1 || dragging) -> {
                        val d = pressed[0].positionChange()
                        travel += d.getDistance()
                        if (afterTap && !dragging && travel >= slop) {
                            dragging = true
                            actions.dragStart()
                        }
                        // Hold back a tap's small wobble (so clicks land where
                        // the pointer is), then catch up once it's a real move.
                        held += d
                        if (held != Offset.Zero && (travel >= slop || dragging)) {
                            val speed = d.getDistance() / density
                            val gain = BASE_GAIN * settings.pointerSpeed * min(MAX_ACCEL, 1f + ACCELERATION * speed)
                            actions.move(held.x / density * gain, held.y / density * gain)
                            held = Offset.Zero
                        }
                    }
                    pressed.size == 2 && maxPointers == 2 -> {
                        val d = centroidChange(pressed)
                        travel += d.getDistance()
                        if (travel > slop && d != Offset.Zero) {
                            val sign = if (settings.naturalScroll) 1f else -1f
                            actions.scroll(sign * d.x / density * SCROLL_GAIN, sign * d.y / density * SCROLL_GAIN)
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
                        val limit = SWIPE_DP * density
                        if (!swiped && swipe.getDistance() > limit) {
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
            val duration = upTime - down.uptimeMillis
            val isTap = travel < slop && duration < if (maxPointers == 1) HOLD_TO_DRAG_MS else TAP_MAX_MS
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

private fun centroidChange(pressed: List<PointerInputChange>): Offset {
    var sx = 0f
    var sy = 0f
    pressed.forEach { val c = it.positionChange(); sx += c.x; sy += c.y }
    return Offset(sx / pressed.size, sy / pressed.size)
}

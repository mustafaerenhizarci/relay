package dev.relay.app.ui.touchpad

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
private const val TAP_MAX_MS = 200L
private const val DOUBLE_TAP_MS = 300L
/** Three-finger travel (dp) that triggers a swipe. */
private const val SWIPE_DP = 56f
/** Finger-spread ratio per zoom step. */
private const val PINCH_STEP = 1.22f
/** A haptic detent every this many dp of scrolling. */
private const val SCROLL_DETENT_DP = 36f

enum class Gesture { SWIPE_UP, SWIPE_DOWN, SWIPE_LEFT, SWIPE_RIGHT, ZOOM_IN, ZOOM_OUT }

interface TouchpadActions {
    fun move(dx: Float, dy: Float)
    fun scroll(dx: Float, dy: Float)
    fun click(button: Button)
    fun dragStart()
    fun dragEnd()
    fun gesture(gesture: Gesture)
    fun scrollDetent()
}

private enum class TwoFinger { UNDECIDED, SCROLL, PINCH }

/**
 * Laptop-trackpad gestures:
 * - one finger moves the pointer (with acceleration), a quick tap clicks
 * - two fingers scroll or pinch to zoom; a two-finger tap right-clicks
 * - three fingers swipe (app switcher / desktops); a three-finger tap middle-clicks
 * - double-tap and hold, then move, drags; lifting the finger drops
 */
fun Modifier.touchpadGestures(settings: TouchSettings, actions: TouchpadActions): Modifier =
    pointerInput(settings) {
        val slop = viewConfiguration.touchSlop
        var lastTapUp = 0L
        var lastTapPos = Offset.Zero
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false)
            val dragging = down.uptimeMillis - lastTapUp < DOUBLE_TAP_MS &&
                (down.position - lastTapPos).getDistance() < 48.dp.toPx()
            if (dragging) actions.dragStart()

            var maxPointers = 1
            var travel = 0f
            var upTime = down.uptimeMillis
            var twoFinger = TwoFinger.UNDECIDED
            var pinchBase = 0f
            var scrollSinceDetent = 0f
            var swipe = Offset.Zero
            var swiped = false
            while (true) {
                val event = awaitPointerEvent()
                val pressed = event.changes.filter { it.pressed }
                maxPointers = max(maxPointers, pressed.size)
                event.changes.firstOrNull()?.let { upTime = it.uptimeMillis }
                if (pressed.isEmpty()) {
                    event.changes.forEach { it.consume() }
                    break
                }
                when {
                    pressed.size == 1 && (maxPointers == 1 || dragging) -> {
                        val d = pressed[0].positionChange()
                        travel += d.getDistance()
                        if (d != Offset.Zero) {
                            val speed = d.getDistance() / density
                            val gain = BASE_GAIN * settings.pointerSpeed * min(MAX_ACCEL, 1f + ACCELERATION * speed)
                            actions.move(d.x / density * gain, d.y / density * gain)
                        }
                    }
                    pressed.size == 2 && maxPointers == 2 -> {
                        val d = centroidChange(pressed)
                        val spread = (pressed[0].position - pressed[1].position).getDistance()
                        val spreadBefore = (pressed[0].previousPosition - pressed[1].previousPosition).getDistance()
                        travel += d.getDistance() + abs(spread - spreadBefore)
                        if (pinchBase == 0f) pinchBase = spread
                        if (twoFinger == TwoFinger.UNDECIDED && travel > slop) {
                            // Fingers moving apart/together faster than they travel together = pinch.
                            twoFinger = if (abs(spread - pinchBase) > travel * 0.6f) TwoFinger.PINCH else TwoFinger.SCROLL
                            pinchBase = spread
                        }
                        when (twoFinger) {
                            TwoFinger.SCROLL -> if (d != Offset.Zero) {
                                val sign = if (settings.naturalScroll) 1f else -1f
                                actions.scroll(sign * d.x / density * SCROLL_GAIN, sign * d.y / density * SCROLL_GAIN)
                                scrollSinceDetent += d.getDistance() / density
                                if (scrollSinceDetent > SCROLL_DETENT_DP) {
                                    scrollSinceDetent = 0f
                                    actions.scrollDetent()
                                }
                            }
                            TwoFinger.PINCH -> when {
                                spread > pinchBase * PINCH_STEP -> { actions.gesture(Gesture.ZOOM_IN); pinchBase = spread }
                                spread < pinchBase / PINCH_STEP -> { actions.gesture(Gesture.ZOOM_OUT); pinchBase = spread }
                            }
                            TwoFinger.UNDECIDED -> {}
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
            val isTap = travel < slop && upTime - down.uptimeMillis < TAP_MAX_MS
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

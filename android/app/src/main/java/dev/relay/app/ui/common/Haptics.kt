package dev.relay.app.ui.common

import android.content.Context
import android.os.Build
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext

/**
 * Touch feedback through the vibrator. View.performHapticFeedback is skipped
 * by many phones (and ignores the system "touch feedback" setting on others),
 * so Relay drives the vibrator directly: predefined effects where the motor
 * can render them crisply, short pulses elsewhere.
 */
class Haptics(context: Context, private val enabled: Boolean) {
    private val vibrator: Vibrator? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            context.getSystemService(VibratorManager::class.java)?.defaultVibrator
        } else {
            @Suppress("DEPRECATION")
            context.getSystemService(Vibrator::class.java)
        }
    private val crisp = Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q && vibrator?.hasAmplitudeControl() == true

    /** Light detent: scrolling, modifier toggles. */
    fun tick() = play(VibrationEffect.EFFECT_TICK, 8)

    /** A click. */
    fun click() = play(VibrationEffect.EFFECT_CLICK, 16)

    /** Right click, drag pick-up, recognised gestures. */
    fun heavy() = play(VibrationEffect.EFFECT_HEAVY_CLICK, 28)

    /** Destructive confirmations. */
    fun double() = play(VibrationEffect.EFFECT_DOUBLE_CLICK, 40)

    private fun play(effect: Int, fallbackMs: Long) {
        val v = vibrator ?: return
        if (!enabled || !v.hasVibrator()) return
        if (crisp && Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            v.vibrate(VibrationEffect.createPredefined(effect))
        } else {
            v.vibrate(VibrationEffect.createOneShot(fallbackMs, VibrationEffect.DEFAULT_AMPLITUDE))
        }
    }
}

@Composable
fun rememberHaptics(enabled: Boolean): Haptics {
    val context = LocalContext.current
    return remember(context, enabled) { Haptics(context, enabled) }
}

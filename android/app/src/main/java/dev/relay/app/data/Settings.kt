package dev.relay.app.data

import android.content.Context
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

data class TouchSettings(
    val naturalScroll: Boolean = true,
    val pointerSpeed: Float = 1.0f,
    val haptics: Boolean = true,
)

class Settings(context: Context) {
    private val prefs = context.getSharedPreferences("settings", Context.MODE_PRIVATE)
    private val _touch = MutableStateFlow(
        TouchSettings(
            naturalScroll = prefs.getBoolean("naturalScroll", true),
            pointerSpeed = prefs.getFloat("pointerSpeed", 1.0f),
            haptics = prefs.getBoolean("haptics", true),
        ),
    )
    val touch: StateFlow<TouchSettings> = _touch.asStateFlow()

    fun update(transform: (TouchSettings) -> TouchSettings) {
        val next = transform(_touch.value)
        prefs.edit()
            .putBoolean("naturalScroll", next.naturalScroll)
            .putFloat("pointerSpeed", next.pointerSpeed)
            .putBoolean("haptics", next.haptics)
            .apply()
        _touch.value = next
    }
}

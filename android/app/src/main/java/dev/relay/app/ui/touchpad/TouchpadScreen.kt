package dev.relay.app.ui.touchpad

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Keyboard
import androidx.compose.material.icons.rounded.KeyboardHide
import androidx.compose.material.icons.rounded.ScreenShare
import androidx.compose.material.icons.rounded.TouchApp
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalIconToggleButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.ui.graphics.Color
import dev.relay.app.ui.screen.ScreenView
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.relay.app.data.HostOs
import dev.relay.app.data.TouchSettings
import dev.relay.app.net.RelayClient
import dev.relay.app.ui.common.rememberHaptics
import dev.relay.proto.Key
import dev.relay.proto.Modifier as Mod
import kotlinx.coroutines.delay
import dev.relay.proto.Button
import dev.relay.proto.ButtonAction

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun TouchpadScreen(client: RelayClient, settings: TouchSettings, os: HostOs, modifier: Modifier = Modifier) {
    val haptics = rememberHaptics(settings.haptics)
    var gestureLabel by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(gestureLabel) {
        if (gestureLabel != null) {
            delay(900)
            gestureLabel = null
        }
    }
    var keyboardOpen by rememberSaveable { mutableStateOf(false) }
    var touched by rememberSaveable { mutableStateOf(false) }
    var pressed by remember { mutableStateOf(false) }
    val imeVisible = WindowInsets.isImeVisible

    // The system back gesture closes the keyboard: reflect it in our toggle.
    var imeWasVisible by remember { mutableStateOf(false) }
    LaunchedEffect(imeVisible) {
        if (imeWasVisible && !imeVisible) keyboardOpen = false
        imeWasVisible = imeVisible
    }

    fun haptic() = haptics.click()

    val actions = remember(client, settings, os, haptics) {
        object : TouchpadActions {
            override fun move(dx: Float, dy: Float) = client.move(dx, dy)
            override fun scroll(dx: Float, dy: Float) = client.scroll(dx, dy)
            override fun click(button: Button) {
                if (button == Button.BUTTON_LEFT) haptics.click() else haptics.heavy()
                client.button(button, ButtonAction.BUTTON_ACTION_CLICK)
            }
            override fun dragStart() {
                haptics.heavy()
                client.button(Button.BUTTON_LEFT, ButtonAction.BUTTON_ACTION_DRAG_DOWN)
            }
            override fun dragEnd() {
                haptics.tick()
                client.button(Button.BUTTON_LEFT, ButtonAction.BUTTON_ACTION_UP)
            }
            override fun scrollDetent() = haptics.tick()
            override fun gesture(gesture: Gesture) {
                haptics.heavy()
                gestureLabel = runGesture(client, os, gesture)
            }
        }
    }

    val surfaceAlpha by animateFloatAsState(if (pressed) 1f else 0.0f, label = "press")

    var showScreen by rememberSaveable { mutableStateOf(false) }

    Column(modifier.fillMaxSize()) {
        SingleChoiceSegmentedButtonRow(
            Modifier
                .fillMaxWidth()
                .padding(start = 16.dp, end = 16.dp, bottom = 10.dp),
        ) {
            listOf(false to "Touchpad", true to "Screen").forEachIndexed { i, (screen, label) ->
                SegmentedButton(
                    selected = showScreen == screen,
                    onClick = { if (showScreen != screen) haptics.tick(); showScreen = screen },
                    shape = SegmentedButtonDefaults.itemShape(i, 2),
                    icon = {
                        Icon(
                            if (screen) Icons.Rounded.ScreenShare else Icons.Rounded.TouchApp,
                            null,
                            Modifier.size(SegmentedButtonDefaults.IconSize),
                        )
                    },
                ) { Text(label) }
            }
        }
        if (showScreen) {
            ScreenView(
                client,
                os,
                haptics,
                Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp)
                    .clip(RoundedCornerShape(28.dp))
                    .background(Color.Black),
            )
        } else Box(
            Modifier
                .weight(1f)
                .fillMaxWidth()
                .padding(horizontal = 16.dp)
                .clip(RoundedCornerShape(28.dp))
                .background(MaterialTheme.colorScheme.surfaceContainerLow)
                .border(1.dp, MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.6f + 0.4f * surfaceAlpha), RoundedCornerShape(28.dp))
                .pointerInput(Unit) {
                    awaitPointerEventScope {
                        while (true) {
                            val e = awaitPointerEvent()
                            pressed = e.changes.any { it.pressed }
                            if (pressed) touched = true
                        }
                    }
                }
                .touchpadGestures(settings, actions),
            contentAlignment = Alignment.Center,
        ) {
            DotGrid()
            gestureLabel?.let { label ->
                Surface(
                    color = MaterialTheme.colorScheme.inverseSurface,
                    contentColor = MaterialTheme.colorScheme.inverseOnSurface,
                    shape = RoundedCornerShape(50),
                    modifier = Modifier.align(Alignment.TopCenter).padding(top = 16.dp),
                ) {
                    Text(label, style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
                }
            }
            val hintAlpha by animateFloatAsState(if (touched) 0f else 1f, label = "hint")
            if (hintAlpha > 0f) {
                Column(Modifier.alpha(hintAlpha), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("Touchpad", style = MaterialTheme.typography.titleMedium)
                    Text(
                        "Tap to click · Two fingers to scroll\nTwo-finger tap for right click\nTap, then touch again and move to drag\nThree-finger swipe for windows and desktops",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                    )
                }
            }
        }

        Row(
            Modifier
                .fillMaxWidth()
                .padding(16.dp)
                .height(64.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            MouseButton("Left", Modifier.weight(1f)) { down ->
                if (down) haptic()
                client.button(Button.BUTTON_LEFT, if (down) ButtonAction.BUTTON_ACTION_DOWN else ButtonAction.BUTTON_ACTION_UP)
            }
            FilledTonalIconToggleButton(
                checked = keyboardOpen,
                onCheckedChange = { keyboardOpen = it },
                modifier = Modifier.size(64.dp),
                shape = RoundedCornerShape(20.dp),
            ) {
                Icon(if (keyboardOpen) Icons.Rounded.KeyboardHide else Icons.Rounded.Keyboard, "Keyboard")
            }
            MouseButton("Right", Modifier.weight(1f)) { down ->
                if (down) haptic()
                client.button(Button.BUTTON_RIGHT, if (down) ButtonAction.BUTTON_ACTION_DOWN else ButtonAction.BUTTON_ACTION_UP)
            }
        }

        KeyboardBar(client, os, keyboardOpen, haptics)
    }
}

/** Sends the OS shortcut behind a touchpad gesture; returns a label to flash. */
private fun runGesture(client: RelayClient, os: HostOs, gesture: Gesture): String {
    val ctrl = Mod.MODIFIER_CTRL_VALUE
    val meta = Mod.MODIFIER_META_VALUE
    return if (os == HostOs.WINDOWS) {
        when (gesture) {
            Gesture.SWIPE_UP -> { client.key(Key.KEY_TAB, meta); "Task view" }
            Gesture.SWIPE_DOWN -> { client.shortcut('d', meta); "Show desktop" }
            Gesture.SWIPE_LEFT -> { client.key(Key.KEY_ARROW_RIGHT, meta or ctrl); "Next desktop" }
            Gesture.SWIPE_RIGHT -> { client.key(Key.KEY_ARROW_LEFT, meta or ctrl); "Previous desktop" }
        }
    } else {
        when (gesture) {
            Gesture.SWIPE_UP -> { client.key(Key.KEY_ARROW_UP, ctrl); "Mission Control" }
            Gesture.SWIPE_DOWN -> { client.key(Key.KEY_ARROW_DOWN, ctrl); "App windows" }
            Gesture.SWIPE_LEFT -> { client.key(Key.KEY_ARROW_RIGHT, ctrl); "Next desktop" }
            Gesture.SWIPE_RIGHT -> { client.key(Key.KEY_ARROW_LEFT, ctrl); "Previous desktop" }
        }
    }
}

/** A physical-feeling mouse button: press = button down, release = button up. */
@Composable
private fun MouseButton(label: String, modifier: Modifier, onChange: (Boolean) -> Unit) {
    var down by remember { mutableStateOf(false) }
    Box(
        modifier
            .fillMaxSize()
            .clip(RoundedCornerShape(20.dp))
            .background(
                if (down) MaterialTheme.colorScheme.primaryContainer
                else MaterialTheme.colorScheme.surfaceContainerHigh,
            )
            .pointerInput(Unit) {
                detectTapGestures(onPress = {
                    down = true
                    onChange(true)
                    tryAwaitRelease()
                    down = false
                    onChange(false)
                })
            },
        contentAlignment = Alignment.Center,
    ) {
        Text(
            label,
            style = MaterialTheme.typography.labelLarge,
            color = if (down) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun DotGrid() {
    val color = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.06f)
    Canvas(Modifier.fillMaxSize()) {
        val step = 22.dp.toPx()
        val r = 1.2.dp.toPx()
        var y = step / 2
        while (y < size.height) {
            var x = step / 2
            while (x < size.width) {
                drawCircle(color, r, Offset(x, y))
                x += step
            }
            y += step
        }
    }
}

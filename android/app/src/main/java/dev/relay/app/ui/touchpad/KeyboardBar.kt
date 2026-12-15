package dev.relay.app.ui.touchpad

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardReturn
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import dev.relay.app.data.HostOs
import dev.relay.app.net.RelayClient
import dev.relay.proto.Key
import dev.relay.proto.Modifier as Mod

/** Zero-width sentinel so a backspace on an "empty" field is still observable. */
private const val SENTINEL = "​"
private fun resetValue() = TextFieldValue(SENTINEL, TextRange(SENTINEL.length))

/**
 * Captures the phone keyboard (IME) and forwards it to the computer:
 * typed text as Unicode, deletions as Backspace, Enter as Enter. A row of
 * sticky modifiers and special keys sits above the keyboard.
 */
@Composable
fun KeyboardBar(client: RelayClient, os: HostOs, visible: Boolean) {
    var value by remember { mutableStateOf(resetValue()) }
    var modifiers by remember { mutableIntStateOf(0) }
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current

    LaunchedEffect(visible) {
        if (visible) {
            focus.requestFocus()
            keyboard?.show()
        } else {
            keyboard?.hide()
        }
    }

    fun press(key: Key) {
        client.key(key, modifiers)
        modifiers = 0
    }

    fun onChange(next: TextFieldValue) {
        val old = value.text.removePrefix(SENTINEL)
        if (!next.text.startsWith(SENTINEL)) {
            // The sentinel was deleted: the user pressed Backspace on an empty field.
            val removed = maxOf(1, value.text.length - next.text.length)
            repeat(removed) { press(Key.KEY_BACKSPACE) }
            value = resetValue()
            return
        }
        val new = next.text.removePrefix(SENTINEL)
        val common = old.commonPrefixWith(new).length
        repeat(old.length - common) { press(Key.KEY_BACKSPACE) }
        val inserted = new.substring(common)
        if (inserted.isNotEmpty()) {
            if (modifiers != 0 && inserted.length == 1 && inserted[0] != '\n') {
                client.shortcut(inserted[0], modifiers)
                modifiers = 0
                value = resetValue()
                return
            }
            inserted.split('\n').forEachIndexed { i, part ->
                if (i > 0) press(Key.KEY_ENTER)
                client.text(part)
            }
        }
        // Start fresh after a line or a long run so the buffer stays small,
        // but never in the middle of an IME composition.
        value = if (next.composition == null && (new.contains('\n') || new.length > 48)) resetValue() else next
    }

    Box {
        // The value-based overload is deliberate: diffing successive values is
        // how IME edits (autocorrect, composition) become keystrokes.
        @Suppress("DEPRECATION")
        BasicTextField(
            value = value,
            onValueChange = ::onChange,
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, autoCorrectEnabled = true),
            modifier = Modifier.size(1.dp).alpha(0f).focusRequester(focus),
        )
        if (visible) {
            Surface(color = MaterialTheme.colorScheme.surfaceContainerHigh, modifier = Modifier.fillMaxWidth()) {
                Row(
                    Modifier
                        .horizontalScroll(rememberScrollState())
                        .padding(horizontal = 8.dp, vertical = 6.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    val metaLabel = if (os == HostOs.MACOS) "⌘" else "Win"
                    val altLabel = if (os == HostOs.MACOS) "⌥" else "Alt"
                    ModChip("Ctrl", Mod.MODIFIER_CTRL_VALUE, modifiers) { modifiers = modifiers xor it }
                    ModChip(altLabel, Mod.MODIFIER_ALT_VALUE, modifiers) { modifiers = modifiers xor it }
                    ModChip(metaLabel, Mod.MODIFIER_META_VALUE, modifiers) { modifiers = modifiers xor it }
                    ModChip("Shift", Mod.MODIFIER_SHIFT_VALUE, modifiers) { modifiers = modifiers xor it }
                    KeyChip("Esc") { press(Key.KEY_ESCAPE) }
                    KeyChip("Tab") { press(Key.KEY_TAB) }
                    KeyIcon(Icons.AutoMirrored.Rounded.KeyboardArrowLeft, "Left") { press(Key.KEY_ARROW_LEFT) }
                    KeyIcon(Icons.Rounded.KeyboardArrowUp, "Up") { press(Key.KEY_ARROW_UP) }
                    KeyIcon(Icons.Rounded.KeyboardArrowDown, "Down") { press(Key.KEY_ARROW_DOWN) }
                    KeyIcon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, "Right") { press(Key.KEY_ARROW_RIGHT) }
                    KeyIcon(Icons.AutoMirrored.Rounded.KeyboardReturn, "Enter") { press(Key.KEY_ENTER) }
                    KeyChip("Del") { press(Key.KEY_DELETE) }
                    listOf(
                        Key.KEY_F1, Key.KEY_F2, Key.KEY_F3, Key.KEY_F4, Key.KEY_F5, Key.KEY_F6,
                        Key.KEY_F7, Key.KEY_F8, Key.KEY_F9, Key.KEY_F10, Key.KEY_F11, Key.KEY_F12,
                    ).forEachIndexed { i, k -> KeyChip("F${i + 1}") { press(k) } }
                }
            }
        }
    }
}

@Composable
private fun ModChip(label: String, bit: Int, current: Int, onToggle: (Int) -> Unit) {
    FilterChip(selected = current and bit != 0, onClick = { onToggle(bit) }, label = { Text(label) })
}

@Composable
private fun KeyChip(label: String, onClick: () -> Unit) {
    FilterChip(selected = false, onClick = onClick, label = { Text(label) })
}

@Composable
private fun KeyIcon(icon: ImageVector, description: String, onClick: () -> Unit) {
    FilterChip(selected = false, onClick = onClick, label = { Icon(icon, description, Modifier.size(18.dp)) })
}

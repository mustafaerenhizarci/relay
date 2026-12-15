package dev.relay.app.ui.touchpad

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.rounded.Backspace
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.ContentCut
import androidx.compose.material.icons.rounded.ContentPaste
import androidx.compose.material.icons.rounded.ContentPasteGo
import androidx.compose.material.icons.rounded.SelectAll
import androidx.compose.material.icons.automirrored.rounded.Undo
import androidx.compose.material3.AssistChip
import androidx.compose.material3.AssistChipDefaults
import androidx.compose.material3.IconButton
import androidx.compose.material3.VerticalDivider
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import dev.relay.app.ui.common.Haptics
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
fun KeyboardBar(client: RelayClient, os: HostOs, visible: Boolean, haptics: Haptics) {
    var value by remember { mutableStateOf(resetValue()) }
    /** What has been typed on the computer, as far as we know (for the preview). */
    var typed by remember { mutableStateOf("") }
    var notice by remember { mutableStateOf<String?>(null) }
    val context = LocalContext.current
    val clipboard = remember(context) { context.getSystemService(ClipboardManager::class.java) }
    // macOS uses ⌘ for editing shortcuts, Windows uses Ctrl.
    val cmd = if (os == HostOs.MACOS) Mod.MODIFIER_META_VALUE else Mod.MODIFIER_CTRL_VALUE

    LaunchedEffect(client) {
        client.clipboard.collect { text ->
            clipboard?.setPrimaryClip(ClipData.newPlainText("Relay", text))
            notice = if (text.isEmpty()) "Computer clipboard is empty" else "Copied to phone · ${text.length} characters"
        }
    }
    LaunchedEffect(notice) {
        if (notice != null) {
            kotlinx.coroutines.delay(2500)
            notice = null
        }
    }

    fun shortcut(c: Char) {
        haptics.tick()
        client.shortcut(c, cmd)
    }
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
        if (modifiers == 0) {
            when (key) {
                Key.KEY_BACKSPACE -> typed = typed.dropLast(1)
                Key.KEY_ENTER -> typed += "\n"
                else -> {}
            }
        }
        modifiers = 0
    }

    fun record(text: String) {
        typed = (typed + text).takeLast(400)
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
                haptics.tick()
                client.shortcut(inserted[0], modifiers)
                modifiers = 0
                value = resetValue()
                return
            }
            inserted.split('\n').forEachIndexed { i, part ->
                if (i > 0) press(Key.KEY_ENTER)
                client.text(part)
                record(part)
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
                Column {
                    TypedPreview(
                        text = notice ?: typed,
                        isNotice = notice != null,
                        onClear = { typed = "" },
                    )
                    Row(
                        Modifier
                            .horizontalScroll(rememberScrollState())
                            .padding(start = 8.dp, end = 8.dp, bottom = 6.dp),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        ActionChip(Icons.Rounded.ContentCopy, "Copy") {
                            shortcut('c')
                            // Give the app a moment to fill the clipboard, then bring it over.
                            client.requestClipboard(delayMs = 250)
                        }
                        ActionChip(Icons.Rounded.ContentPaste, "Paste") { shortcut('v') }
                        ActionChip(Icons.Rounded.ContentPasteGo, "Paste from phone") {
                            val text = clipboard?.primaryClip?.takeIf { it.itemCount > 0 }
                                ?.getItemAt(0)?.coerceToText(context)?.toString()
                            if (text.isNullOrEmpty()) {
                                notice = "Phone clipboard is empty"
                            } else {
                                haptics.tick()
                                client.pasteText(text)
                                record(text)
                            }
                        }
                        ActionChip(Icons.Rounded.ContentCut, "Cut") { shortcut('x') }
                        ActionChip(Icons.Rounded.SelectAll, "Select all") { shortcut('a') }
                        ActionChip(Icons.AutoMirrored.Rounded.Undo, "Undo") { shortcut('z') }
                        VerticalDivider(Modifier.height(24.dp).padding(horizontal = 2.dp))
                        val metaLabel = if (os == HostOs.MACOS) "⌘" else "Win"
                        val altLabel = if (os == HostOs.MACOS) "⌥" else "Alt"
                        val toggle: (Int) -> Unit = { haptics.tick(); modifiers = modifiers xor it }
                        ModChip("Ctrl", Mod.MODIFIER_CTRL_VALUE, modifiers, toggle)
                        ModChip(altLabel, Mod.MODIFIER_ALT_VALUE, modifiers, toggle)
                        ModChip(metaLabel, Mod.MODIFIER_META_VALUE, modifiers, toggle)
                        ModChip("Shift", Mod.MODIFIER_SHIFT_VALUE, modifiers, toggle)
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
}

/** The tail of what was typed, so you can follow along without looking up. */
@Composable
private fun TypedPreview(text: String, isNotice: Boolean, onClear: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp, top = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val empty = text.isEmpty()
        Text(
            when {
                empty -> "Type on your phone — it appears on your computer"
                isNotice -> text
                else -> text.substringAfterLast('\n').ifEmpty { "↵" }.takeLast(120)
            },
            style = if (empty || isNotice) MaterialTheme.typography.bodySmall
            else MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace),
            color = when {
                isNotice -> MaterialTheme.colorScheme.primary
                empty -> MaterialTheme.colorScheme.onSurfaceVariant
                else -> MaterialTheme.colorScheme.onSurface
            },
            maxLines = 1,
            overflow = TextOverflow.Clip,
            modifier = Modifier.weight(1f).padding(vertical = 10.dp),
        )
        if (!empty && !isNotice) {
            IconButton(onClick = onClear) { Icon(Icons.Rounded.Backspace, "Clear preview", Modifier.size(18.dp)) }
        } else {
            Spacer(Modifier.width(4.dp))
        }
    }
}

@Composable
private fun ActionChip(icon: ImageVector, label: String, onClick: () -> Unit) {
    AssistChip(
        onClick = onClick,
        label = { Text(label) },
        leadingIcon = { Icon(icon, null, Modifier.size(AssistChipDefaults.IconSize)) },
    )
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

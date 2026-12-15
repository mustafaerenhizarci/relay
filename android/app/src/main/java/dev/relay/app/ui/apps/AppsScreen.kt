package dev.relay.app.ui.apps

import android.graphics.Bitmap
import android.view.HapticFeedbackConstants
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Fullscreen
import androidx.compose.material.icons.rounded.GridView
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.PowerSettingsNew
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.relay.app.data.HostOs
import dev.relay.app.net.RelayClient
import dev.relay.app.net.RemoteApp
import dev.relay.proto.AppActionKind

/** Open apps (macOS) or windows (Windows): tap to bring to front. */
@Composable
fun AppsScreen(client: RelayClient, os: HostOs, haptics: Boolean, modifier: Modifier = Modifier) {
    DisposableEffect(client) {
        client.watchApps(true)
        onDispose { client.watchApps(false) }
    }
    val apps by client.apps.collectAsState()
    val icons by client.icons.collectAsState()
    val snackbar = remember { SnackbarHostState() }
    LaunchedEffect(client) { client.errors.collect { snackbar.showSnackbar(it) } }

    val view = LocalView.current
    fun act(app: RemoteApp, kind: AppActionKind) {
        if (haptics) view.performHapticFeedback(HapticFeedbackConstants.CONTEXT_CLICK)
        client.appAction(app.id, kind)
    }

    var query by rememberSaveable { mutableStateOf("") }
    var forceQuit by remember { mutableStateOf<RemoteApp?>(null) }
    val windows = os == HostOs.WINDOWS

    Box(modifier.fillMaxSize()) {
        val list = apps
        when {
            list == null -> CircularProgressIndicator(Modifier.align(Alignment.Center))
            list.isEmpty() -> Empty(Modifier.align(Alignment.Center))
            else -> {
                // Stable order: rows don't jump when an app comes to the front.
                val shown = list
                    .filter { query.isBlank() || it.name.contains(query, true) || it.title.contains(query, true) }
                    .sortedWith(compareBy({ it.name.lowercase() }, { it.title.lowercase() }))
                LazyColumn(
                    contentPadding = PaddingValues(horizontal = 16.dp, vertical = 12.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    if (list.size > 6) {
                        item(key = "search") {
                            OutlinedTextField(
                                value = query,
                                onValueChange = { query = it },
                                placeholder = { Text(if (windows) "Search windows" else "Search apps") },
                                leadingIcon = { Icon(Icons.Rounded.Search, null) },
                                singleLine = true,
                                shape = RoundedCornerShape(16.dp),
                                modifier = Modifier.fillMaxWidth().padding(bottom = 4.dp),
                            )
                        }
                    }
                    items(shown, key = { it.id }) { app ->
                        AppRow(
                            app = app,
                            icon = icons[app.id],
                            windows = windows,
                            onAction = { act(app, it) },
                            onForceQuit = { forceQuit = app },
                            modifier = Modifier.animateItem(),
                        )
                    }
                    item(key = "hint") {
                        Text(
                            "Tap to bring to front · hold for more",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            textAlign = TextAlign.Center,
                            modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
                        )
                    }
                }
            }
        }
        SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter))
    }

    forceQuit?.let { app ->
        AlertDialog(
            onDismissRequest = { forceQuit = null },
            title = { Text("Force quit ${app.name}?") },
            text = { Text("Unsaved changes in this app will be lost.") },
            confirmButton = {
                TextButton(onClick = { act(app, AppActionKind.APP_ACTION_FORCE_QUIT); forceQuit = null }) {
                    Text("Force quit", color = MaterialTheme.colorScheme.error)
                }
            },
            dismissButton = { TextButton(onClick = { forceQuit = null }) { Text("Cancel") } },
        )
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun AppRow(
    app: RemoteApp,
    icon: Bitmap?,
    windows: Boolean,
    onAction: (AppActionKind) -> Unit,
    onForceQuit: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var menu by remember { mutableStateOf(false) }
    val colors = MaterialTheme.colorScheme
    Surface(
        color = if (app.active) colors.primaryContainer else colors.surfaceContainer,
        contentColor = if (app.active) colors.onPrimaryContainer else colors.onSurface,
        shape = RoundedCornerShape(18.dp),
        modifier = modifier.fillMaxWidth(),
    ) {
        Box {
            Row(
                Modifier
                    .combinedClickable(
                        onClick = { onAction(AppActionKind.APP_ACTION_ACTIVATE) },
                        onLongClick = { menu = true },
                    )
                    .padding(start = 14.dp, top = 10.dp, bottom = 10.dp, end = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                AppIcon(app, icon)
                Spacer(Modifier.width(14.dp))
                Column(Modifier.weight(1f)) {
                    Text(app.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    val subtitle = when {
                        app.title.isNotBlank() && app.title != app.name -> app.title
                        app.active -> "In front"
                        else -> null
                    }
                    if (subtitle != null) {
                        Text(
                            subtitle,
                            style = MaterialTheme.typography.bodySmall,
                            color = if (app.active) colors.onPrimaryContainer.copy(alpha = 0.8f) else colors.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                IconButton(onClick = { onAction(AppActionKind.APP_ACTION_FULLSCREEN) }) {
                    Icon(Icons.Rounded.Fullscreen, if (windows) "Maximize" else "Fullscreen")
                }
                IconButton(onClick = { onAction(AppActionKind.APP_ACTION_CLOSE) }) {
                    Icon(Icons.Rounded.Close, if (windows) "Close window" else "Quit")
                }
            }
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                DropdownMenuItem(
                    text = { Text("Bring to front") },
                    leadingIcon = { Icon(Icons.AutoMirrored.Rounded.OpenInNew, null) },
                    onClick = { menu = false; onAction(AppActionKind.APP_ACTION_ACTIVATE) },
                )
                DropdownMenuItem(
                    text = { Text(if (windows) "Maximize / restore" else "Toggle fullscreen") },
                    leadingIcon = { Icon(Icons.Rounded.Fullscreen, null) },
                    onClick = { menu = false; onAction(AppActionKind.APP_ACTION_FULLSCREEN) },
                )
                DropdownMenuItem(
                    text = { Text(if (windows) "Close window" else "Quit") },
                    leadingIcon = { Icon(Icons.Rounded.Close, null) },
                    onClick = { menu = false; onAction(AppActionKind.APP_ACTION_CLOSE) },
                )
                DropdownMenuItem(
                    text = { Text("Force quit", color = colors.error) },
                    leadingIcon = { Icon(Icons.Rounded.PowerSettingsNew, null, tint = colors.error) },
                    onClick = { menu = false; onForceQuit() },
                )
            }
        }
    }
}

@Composable
private fun AppIcon(app: RemoteApp, icon: Bitmap?) {
    if (icon != null) {
        val image = remember(icon) { icon.asImageBitmap() }
        Image(image, null, Modifier.size(40.dp))
    } else {
        Box(
            Modifier.size(40.dp).clip(CircleShape).background(MaterialTheme.colorScheme.secondaryContainer),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                app.name.take(1).uppercase(),
                style = MaterialTheme.typography.titleMedium,
                color = MaterialTheme.colorScheme.onSecondaryContainer,
            )
        }
    }
}

@Composable
private fun Empty(modifier: Modifier = Modifier) {
    Column(
        modifier.padding(32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(Icons.Rounded.GridView, null, Modifier.size(56.dp), tint = MaterialTheme.colorScheme.primary)
        Text("No open apps", style = MaterialTheme.typography.titleLarge)
        Text(
            "Apps you open on your computer show up here.",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
    }
}

package dev.relay.app.ui.apps

import android.graphics.Bitmap
import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.DesktopWindows
import androidx.compose.material.icons.rounded.Fullscreen
import androidx.compose.material.icons.rounded.GridView
import androidx.compose.material.icons.rounded.Monitor
import androidx.compose.material.icons.rounded.PowerSettingsNew
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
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
import kotlinx.coroutines.launch
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SegmentedButton
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.relay.app.data.HostOs
import dev.relay.app.net.RelayClient
import dev.relay.app.net.RemoteApp
import dev.relay.app.net.RemoteDisplay
import dev.relay.app.ui.common.rememberHaptics
import dev.relay.proto.AppActionKind

/** "Open now" (running apps) and "All apps" (installed apps to start). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AppsScreen(client: RelayClient, os: HostOs, hapticsOn: Boolean, modifier: Modifier = Modifier) {
    var showAll by rememberSaveable { mutableStateOf(false) }
    val haptics = rememberHaptics(hapticsOn)
    val snackbar = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    Column(modifier.fillMaxSize()) {
        SingleChoiceSegmentedButtonRow(
            Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 8.dp),
        ) {
            listOf("Open now", "All apps").forEachIndexed { i, label ->
                SegmentedButton(
                    selected = showAll == (i == 1),
                    onClick = { haptics.tick(); showAll = i == 1 },
                    shape = SegmentedButtonDefaults.itemShape(i, 2),
                ) { Text(label) }
            }
        }
        Box(Modifier.weight(1f)) {
            if (showAll) {
                LaunchGrid(client, onLaunch = { app ->
                    haptics.click()
                    client.launch(app)
                    scope.launch { snackbar.showSnackbar("Opening ${app.name}…") }
                })
                SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter))
            } else {
                OpenApps(client, os, hapticsOn)
            }
        }
    }
}

/**
 * Open apps (macOS) or windows (Windows) as a launcher-style grid, grouped by
 * screen when several are connected. Tap brings an app to the front; hold
 * opens a sheet with fullscreen, move-to-screen and quit.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun OpenApps(client: RelayClient, os: HostOs, hapticsOn: Boolean, modifier: Modifier = Modifier) {
    DisposableEffect(client) {
        client.watchApps(true)
        onDispose { client.watchApps(false) }
    }
    val apps by client.apps.collectAsState()
    val icons by client.icons.collectAsState()
    val displays by client.displays.collectAsState()
    val haptics = rememberHaptics(hapticsOn)
    val snackbar = remember { SnackbarHostState() }
    LaunchedEffect(client) { client.errors.collect { snackbar.showSnackbar(it) } }

    var query by rememberSaveable { mutableStateOf("") }
    var selected by remember { mutableStateOf<RemoteApp?>(null) }
    var forceQuit by remember { mutableStateOf<RemoteApp?>(null) }
    val windows = os == HostOs.WINDOWS

    fun act(app: RemoteApp, kind: AppActionKind) {
        if (kind == AppActionKind.APP_ACTION_ACTIVATE) haptics.click() else haptics.heavy()
        client.appAction(app.id, kind)
    }

    Box(modifier.fillMaxSize()) {
        val list = apps
        when {
            list == null -> CircularProgressIndicator(Modifier.align(Alignment.Center))
            list.isEmpty() -> Empty(Modifier.align(Alignment.Center))
            else -> {
                val filtered = list
                    .filter { query.isBlank() || it.name.contains(query, true) || it.title.contains(query, true) }
                    // Stable order: tiles don't jump when an app comes to the front.
                    .sortedWith(compareBy({ it.name.lowercase() }, { it.title.lowercase() }))
                val sections: List<Pair<RemoteDisplay?, List<RemoteApp>>> =
                    if (displays.size > 1) {
                        displays.map { d -> d to filtered.filter { it.displayId == d.id } }
                            .plus(null to filtered.filter { a -> displays.none { it.id == a.displayId } })
                            .filter { it.second.isNotEmpty() }
                    } else {
                        listOf(null to filtered)
                    }

                LazyVerticalGrid(
                    columns = GridCells.Adaptive(minSize = 96.dp),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                    modifier = Modifier.fillMaxSize(),
                ) {
                    if (list.size > 8) {
                        item(key = "search", span = { GridItemSpan(maxLineSpan) }) {
                            OutlinedTextField(
                                value = query,
                                onValueChange = { query = it },
                                placeholder = { Text(if (windows) "Search windows" else "Search apps") },
                                leadingIcon = { Icon(Icons.Rounded.Search, null) },
                                singleLine = true,
                                shape = RoundedCornerShape(16.dp),
                                modifier = Modifier.fillMaxWidth().padding(horizontal = 4.dp),
                            )
                        }
                    }
                    if (displays.size > 1) {
                        item(key = "screens", span = { GridItemSpan(maxLineSpan) }) {
                            ScreenStrip(displays, list)
                        }
                    }
                    sections.forEach { (display, items) ->
                        if (display != null || displays.size > 1) {
                            item(key = "h-${display?.id ?: "other"}", span = { GridItemSpan(maxLineSpan) }) {
                                SectionHeader(display?.name ?: "Other", items.size)
                            }
                        }
                        items(items, key = { it.id }) { app ->
                            AppTile(
                                app = app,
                                icon = icons[app.id],
                                onClick = { act(app, AppActionKind.APP_ACTION_ACTIVATE) },
                                onLongClick = { haptics.heavy(); selected = app },
                                modifier = Modifier.animateItem(),
                            )
                        }
                    }
                    item(key = "hint", span = { GridItemSpan(maxLineSpan) }) {
                        Text(
                            "Tap to bring to front · hold for more",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            textAlign = TextAlign.Center,
                            modifier = Modifier.fillMaxWidth().padding(vertical = 12.dp),
                        )
                    }
                }
            }
        }
        SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter))
    }

    selected?.let { app ->
        // Follow the live entry so the sheet reflects moves / focus changes.
        val live = apps?.firstOrNull { it.id == app.id } ?: app
        ModalBottomSheet(onDismissRequest = { selected = null }) {
            AppSheet(
                app = live,
                icon = icons[live.id],
                windows = windows,
                displays = displays,
                onAction = { kind -> act(live, kind); selected = null },
                onMove = { display -> haptics.heavy(); client.moveToDisplay(live.id, display.id); selected = null },
                onForceQuit = { forceQuit = live; selected = null },
            )
        }
    }

    forceQuit?.let { app ->
        AlertDialog(
            onDismissRequest = { forceQuit = null },
            title = { Text("Force quit ${app.name}?") },
            text = { Text("Unsaved changes in this app will be lost.") },
            confirmButton = {
                TextButton(onClick = {
                    haptics.double()
                    client.appAction(app.id, AppActionKind.APP_ACTION_FORCE_QUIT)
                    forceQuit = null
                }) { Text("Force quit", color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { forceQuit = null }) { Text("Cancel") } },
        )
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun AppTile(
    app: RemoteApp,
    icon: Bitmap?,
    onClick: () -> Unit,
    onLongClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = MaterialTheme.colorScheme
    val background by animateColorAsState(
        if (app.active) colors.primaryContainer else colors.surfaceContainer,
        label = "tile",
    )
    Column(
        modifier
            .clip(RoundedCornerShape(22.dp))
            .background(background)
            .border(
                width = if (app.active) 1.5.dp else 0.dp,
                color = if (app.active) colors.primary.copy(alpha = 0.6f) else Color.Transparent,
                shape = RoundedCornerShape(22.dp),
            )
            .combinedClickable(onClick = onClick, onLongClick = onLongClick)
            .padding(horizontal = 8.dp, vertical = 14.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        AppIcon(app, icon, 52)
        Spacer(Modifier.height(10.dp))
        Text(
            app.name,
            style = MaterialTheme.typography.labelLarge,
            color = if (app.active) colors.onPrimaryContainer else colors.onSurface,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
        )
        val sub = when {
            app.active -> "In front"
            app.title.isNotBlank() && app.title != app.name -> app.title
            else -> " "
        }
        Text(
            sub,
            style = MaterialTheme.typography.labelSmall,
            color = if (app.active) colors.primary else colors.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
        )
    }
}

/** Mini map of the connected screens with the number of apps on each. */
@Composable
private fun ScreenStrip(displays: List<RemoteDisplay>, apps: List<RemoteApp>) {
    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 4.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.Bottom,
    ) {
        val maxW = displays.maxOf { it.width }.coerceAtLeast(1)
        displays.forEach { d ->
            val count = apps.count { it.displayId == d.id }
            val front = apps.any { it.displayId == d.id && it.active }
            val w = (96f * d.width / maxW).coerceIn(56f, 96f)
            val ratio = if (d.height > 0) d.width.toFloat() / d.height else 16f / 10f
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Box(
                    Modifier
                        .width(w.dp)
                        .aspectRatio(ratio.coerceIn(1f, 2.4f))
                        .clip(RoundedCornerShape(8.dp))
                        .background(if (front) MaterialTheme.colorScheme.primary.copy(alpha = 0.25f) else MaterialTheme.colorScheme.surfaceContainerHigh)
                        .border(1.5.dp, if (front) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(8.dp)),
                    contentAlignment = Alignment.Center,
                ) {
                    Text("$count", style = MaterialTheme.typography.titleMedium)
                }
                Spacer(Modifier.height(4.dp))
                Text(d.name, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
            }
        }
    }
}

@Composable
private fun SectionHeader(title: String, count: Int) {
    Row(Modifier.fillMaxWidth().padding(start = 6.dp, top = 10.dp, bottom = 2.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(Icons.Rounded.Monitor, null, Modifier.size(16.dp), tint = MaterialTheme.colorScheme.primary)
        Spacer(Modifier.width(8.dp))
        Text(title, style = MaterialTheme.typography.titleSmall)
        Spacer(Modifier.width(6.dp))
        Text("$count", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun AppSheet(
    app: RemoteApp,
    icon: Bitmap?,
    windows: Boolean,
    displays: List<RemoteDisplay>,
    onAction: (AppActionKind) -> Unit,
    onMove: (RemoteDisplay) -> Unit,
    onForceQuit: () -> Unit,
) {
    Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(bottom = 12.dp)) {
        Row(Modifier.padding(horizontal = 24.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            AppIcon(app, icon, 48)
            Spacer(Modifier.width(16.dp))
            Column(Modifier.weight(1f)) {
                Text(app.name, style = MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                val where = displays.firstOrNull { it.id == app.displayId }?.name
                val sub = listOfNotNull(
                    app.title.takeIf { it.isNotBlank() && it != app.name },
                    where?.takeIf { displays.size > 1 },
                ).joinToString(" · ")
                if (sub.isNotEmpty()) {
                    Text(sub, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2)
                }
            }
        }
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            BigAction(Icons.AutoMirrored.Rounded.OpenInNew, "Front", Modifier.weight(1f)) { onAction(AppActionKind.APP_ACTION_ACTIVATE) }
            BigAction(Icons.Rounded.Fullscreen, if (windows) "Maximize" else "Fullscreen", Modifier.weight(1f)) {
                onAction(AppActionKind.APP_ACTION_FULLSCREEN)
            }
            BigAction(Icons.Rounded.Close, if (windows) "Close" else "Quit", Modifier.weight(1f)) { onAction(AppActionKind.APP_ACTION_CLOSE) }
        }
        if (displays.size > 1) {
            Text(
                "Move to screen",
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(start = 24.dp, top = 12.dp, bottom = 4.dp),
            )
            displays.forEach { d ->
                val here = d.id == app.displayId
                ListItem(
                    headlineContent = { Text(d.name) },
                    supportingContent = { Text(if (here) "Currently here" else "${d.width} × ${d.height}") },
                    leadingContent = { Icon(if (d.primary) Icons.Rounded.DesktopWindows else Icons.Rounded.Monitor, null) },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    modifier = Modifier
                        .padding(horizontal = 8.dp)
                        .clip(RoundedCornerShape(16.dp))
                        .combinedClickableIf(!here) { onMove(d) },
                )
            }
        }
        TextButton(
            onClick = onForceQuit,
            modifier = Modifier.padding(start = 12.dp, top = 8.dp),
        ) {
            Icon(Icons.Rounded.PowerSettingsNew, null, tint = MaterialTheme.colorScheme.error)
            Spacer(Modifier.width(8.dp))
            Text("Force quit", color = MaterialTheme.colorScheme.error)
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
private fun Modifier.combinedClickableIf(enabled: Boolean, onClick: () -> Unit): Modifier =
    if (enabled) combinedClickable(onClick = onClick) else this

@Composable
private fun BigAction(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, modifier: Modifier, onClick: () -> Unit) {
    FilledTonalButton(
        onClick = onClick,
        modifier = modifier.height(72.dp),
        shape = RoundedCornerShape(20.dp),
        contentPadding = PaddingValues(4.dp),
    ) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Icon(icon, null)
            Spacer(Modifier.height(4.dp))
            Text(label, style = MaterialTheme.typography.labelMedium, maxLines = 1)
        }
    }
}

@Composable
private fun AppIcon(app: RemoteApp, icon: Bitmap?, sizeDp: Int) {
    if (icon != null) {
        val image = remember(icon) { icon.asImageBitmap() }
        Image(image, null, Modifier.size(sizeDp.dp))
    } else {
        Box(
            Modifier.size(sizeDp.dp).clip(CircleShape).background(MaterialTheme.colorScheme.secondaryContainer),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                app.name.take(1).uppercase(),
                style = MaterialTheme.typography.titleLarge,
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

@Suppress("unused")
private val unusedSurface: @Composable () -> Unit = { Surface {} }

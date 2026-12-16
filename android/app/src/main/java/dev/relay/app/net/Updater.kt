package dev.relay.app.net

import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.core.content.FileProvider
import androidx.core.net.toUri
import dev.relay.app.BuildConfig
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

/**
 * Finds new Relay releases on GitHub and downloads the APK in the background.
 * Installing needs one tap: Android doesn't let apps outside a store update
 * themselves silently. The system installer only accepts an APK signed with
 * the same key as this app, so a tampered download can't be installed.
 */
class Updater(private val context: Context) {
    sealed interface State {
        data object Idle : State
        data class Downloading(val version: String) : State
        data class Ready(val version: String, val apk: File) : State
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val _state = MutableStateFlow<State>(State.Idle)
    val state: StateFlow<State> = _state.asStateFlow()
    private val dir = File(context.cacheDir, "updates")
    @Volatile private var lastCheck = 0L

    /** Checks GitHub at most once an hour (called whenever the app opens). */
    fun check() {
        // Debug builds are signed with another key and can't take release APKs.
        if (BuildConfig.DEBUG || _state.value is State.Downloading) return
        val now = System.currentTimeMillis()
        if (now - lastCheck < CHECK_INTERVAL_MS) return
        lastCheck = now
        scope.launch {
            runCatching { checkNow() }.onFailure {
                lastCheck = now - CHECK_INTERVAL_MS + RETRY_MS // try again in 5 minutes
                if (_state.value is State.Downloading) _state.value = State.Idle
            }
        }
    }

    private fun checkNow() {
        val release = JSONObject(get(LATEST).bufferedReader().use { it.readText() })
        if (release.optBoolean("draft") || release.optBoolean("prerelease")) return
        val version = release.getString("tag_name").removePrefix("v")
        if (!isNewer(version, BuildConfig.VERSION_NAME)) {
            dir.deleteRecursively()
            _state.value = State.Idle
            return
        }
        val name = "Relay-$version-android.apk"
        val assets = release.getJSONArray("assets")
        val asset = (0 until assets.length()).map { assets.getJSONObject(it) }
            .firstOrNull { it.getString("name") == name } ?: return // not uploaded yet
        val size = asset.getLong("size")
        val apk = File(dir, name)
        if (apk.length() != size) {
            _state.value = State.Downloading(version)
            dir.deleteRecursively()
            dir.mkdirs()
            val part = File(dir, "$name.part")
            get(asset.getString("browser_download_url")).use { input ->
                part.outputStream().use { input.copyTo(it) }
            }
            if (part.length() != size || !part.renameTo(apk)) {
                part.delete()
                error("download incomplete")
            }
        }
        _state.value = State.Ready(version, apk)
    }

    /**
     * Opens the system installer. The first time, Android asks to allow
     * installs from Relay; returns false then, so the user taps again after.
     */
    fun install(context: Context): Boolean {
        val ready = _state.value as? State.Ready ?: return false
        if (!context.packageManager.canRequestPackageInstalls()) {
            context.startActivity(
                Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, "package:${context.packageName}".toUri())
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
            return false
        }
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.updates", ready.apk)
        context.startActivity(
            Intent(Intent.ACTION_VIEW)
                .setDataAndType(uri, "application/vnd.android.package-archive")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK),
        )
        return true
    }

    private fun get(url: String) = (URL(url).openConnection() as HttpURLConnection).run {
        connectTimeout = 15_000
        readTimeout = 60_000
        setRequestProperty("User-Agent", "Relay/${BuildConfig.VERSION_NAME}")
        setRequestProperty("Accept", "application/vnd.github+json")
        if (responseCode != 200) error("HTTP $responseCode")
        inputStream
    }

    companion object {
        private const val LATEST = "https://api.github.com/repos/mustafaerenhizarci/relay/releases/latest"
        private const val CHECK_INTERVAL_MS = 60 * 60 * 1000L
        private const val RETRY_MS = 5 * 60 * 1000L

        /** `major.minor.patch` comparison; anything unparsable is not newer. */
        fun isNewer(candidate: String, current: String): Boolean {
            fun parse(v: String): List<Int>? = v.substringBefore('-').split('.').map { it.toIntOrNull() ?: return null }
                .takeIf { it.size == 3 }
            val a = parse(candidate) ?: return false
            val b = parse(current) ?: return false
            for (i in 0..2) if (a[i] != b[i]) return a[i] > b[i]
            return false
        }
    }
}

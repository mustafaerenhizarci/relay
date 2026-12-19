package dev.relay.app.net

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.Build
import dev.relay.app.BuildConfig
import dev.relay.app.data.Host
import dev.relay.app.data.HostOs
import dev.relay.app.data.HostStore
import dev.relay.proto.AppAction
import dev.relay.proto.AppActionKind
import dev.relay.proto.AuthRequest
import dev.relay.proto.ClipboardGet
import dev.relay.proto.ClipboardSet
import dev.relay.proto.MediaAction
import dev.relay.proto.MediaKey
import dev.relay.proto.Button
import dev.relay.proto.ButtonAction
import dev.relay.proto.ClientMessage
import dev.relay.proto.Hello
import dev.relay.proto.Key
import dev.relay.proto.KeyPress
import dev.relay.proto.MuteSet
import dev.relay.proto.Os
import dev.relay.proto.PairRequest
import dev.relay.proto.Ping
import dev.relay.proto.PointerButton
import dev.relay.proto.PointerMove
import dev.relay.proto.PointerPacket
import dev.relay.proto.Scroll
import dev.relay.proto.ServerMessage
import dev.relay.proto.TextInput
import dev.relay.proto.VolumeSet
import dev.relay.proto.WatchMedia
import dev.relay.proto.AppVolumeSet
import dev.relay.proto.VolumeStep
import dev.relay.proto.WatchApps
import dev.relay.proto.ScreenFrame
import dev.relay.proto.PointerTo
import dev.relay.proto.ScreenAck
import dev.relay.proto.WatchScreen
import dev.relay.proto.LaunchApp
import dev.relay.proto.ListInstalled
import dev.relay.proto.PowerCommand
import dev.relay.proto.PowerAction
import dev.relay.proto.WatchStats
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.IOException
import java.net.InetSocketAddress
import java.net.Socket
import java.util.concurrent.atomic.AtomicInteger
import javax.net.ssl.SSLSocket

sealed interface ConnState {
    data object Idle : ConnState
    data class Connecting(val hostName: String, val retrying: Boolean) : ConnState
    data class Connected(val host: Host) : ConnState
    data class Failed(val reason: FailReason, val message: String) : ConnState
}

enum class FailReason { UNPAIRED, PAIRING_REJECTED, UPDATE_NEEDED, UNREACHABLE }

data class Volume(val level: Float, val muted: Boolean)

/** A running app (macOS) or window (Windows) on the computer. */
data class RemoteApp(
    val id: String,
    val name: String,
    val title: String,
    val active: Boolean,
    val displayId: String,
)

/** A screen connected to the computer. */
data class RemoteDisplay(val id: String, val name: String, val primary: Boolean, val width: Int, val height: Int)

/** Live figures from the computer's System screen. */
data class Stats(
    val cpuPercent: Float,
    val memoryUsed: Long,
    val memoryTotal: Long,
    val diskUsed: Long,
    val diskTotal: Long,
    val uptimeSecs: Long,
    /** -1 if the computer has no battery. */
    val batteryPercent: Int,
    val charging: Boolean,
    val top: List<ProcessUsage>,
)

data class ProcessUsage(val name: String, val cpuPercent: Float, val memoryBytes: Long)

/** Details that don't change, sent once per watch. */
data class SystemInfo(val osName: String, val cpuName: String, val cores: Int)

/** The live screen view's status, from the computer. */
data class ScreenStatus(
    val permission: Boolean,
    val error: String,
    val displays: List<RemoteDisplay>,
    val displayId: String,
)

/** One decoded screen frame. */
class ScreenImage(val bitmap: Bitmap, val displayId: String, val seq: Int)

/** What the computer is playing; [elapsedAt] is when [elapsedSecs] was true (elapsedRealtime). */
data class NowPlaying(
    val title: String,
    val artist: String,
    val album: String,
    val appName: String,
    val playing: Boolean,
    val durationSecs: Float,
    val elapsedSecs: Float,
    val elapsedAt: Long,
    val artwork: Bitmap?,
)

/** An app in the computer's volume mixer. */
data class AppVolume(val id: String, val name: String, val level: Float, val muted: Boolean, val playing: Boolean)

data class Mixer(val supported: Boolean, val message: String, val apps: List<AppVolume>)

/** An app installed on the computer that can be started. */
data class InstalledApp(val id: String, val name: String)

private class FatalError(val reason: FailReason, message: String) : Exception(message)

/** The single connection to a computer, with automatic reconnects. */
class RelayClient(
    private val store: HostStore,
    private val discovery: Discovery,
    iconDir: java.io.File,
) {
    private val iconCache = IconCache(iconDir)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val ids = AtomicInteger(1)

    private val _state = MutableStateFlow<ConnState>(ConnState.Idle)
    val state: StateFlow<ConnState> = _state.asStateFlow()

    private val _volume = MutableStateFlow<Volume?>(null)
    val volume: StateFlow<Volume?> = _volume.asStateFlow()

    /** False when the computer cannot inject input (macOS Accessibility). */
    private val _inputPermission = MutableStateFlow(true)
    val inputPermission: StateFlow<Boolean> = _inputPermission.asStateFlow()

    /** Open apps on the computer while the Apps screen watches; null until the first list. */
    private val _apps = MutableStateFlow<List<RemoteApp>?>(null)
    val apps: StateFlow<List<RemoteApp>?> = _apps.asStateFlow()

    /** App icons by app id; the computer sends each icon once per connection. */
    private val _icons = MutableStateFlow<Map<String, Bitmap>>(emptyMap())
    val icons: StateFlow<Map<String, Bitmap>> = _icons.asStateFlow()

    /** Human-readable errors reported by the computer (e.g. an app refused to quit). */
    private val _errors = MutableSharedFlow<String>(extraBufferCapacity = 4)
    val errors: SharedFlow<String> = _errors

    /** Screens connected to the computer (sent with the app list). */
    private val _displays = MutableStateFlow<List<RemoteDisplay>>(emptyList())
    val displays: StateFlow<List<RemoteDisplay>> = _displays.asStateFlow()

    /** The computer's clipboard text, each time it is requested. */
    private val _clipboard = MutableSharedFlow<String>(extraBufferCapacity = 2)
    val clipboard: SharedFlow<String> = _clipboard

    private val _stats = MutableStateFlow<Stats?>(null)
    val stats: StateFlow<Stats?> = _stats.asStateFlow()
    private val _systemInfo = MutableStateFlow<SystemInfo?>(null)
    val systemInfo: StateFlow<SystemInfo?> = _systemInfo.asStateFlow()

    /** Apps installed on the computer; null until the list arrives. */
    private val _installed = MutableStateFlow<List<InstalledApp>?>(null)
    val installed: StateFlow<List<InstalledApp>?> = _installed.asStateFlow()
    private val _installedIcons = MutableStateFlow<Map<String, Bitmap>>(emptyMap())
    val installedIcons: StateFlow<Map<String, Bitmap>> = _installedIcons.asStateFlow()
    @Volatile private var askedForIcons = false

    @Volatile private var watchingApps = false
    @Volatile private var watchingStats = false
    @Volatile private var watchingMedia = false

    private val _nowPlaying = MutableStateFlow<NowPlaying?>(null)
    val nowPlaying: StateFlow<NowPlaying?> = _nowPlaying.asStateFlow()
    private var artworkId = ""
    private var artwork: Bitmap? = null
    private val _mixer = MutableStateFlow<Mixer?>(null)
    val mixer: StateFlow<Mixer?> = _mixer.asStateFlow()
    private val _mixerIcons = MutableStateFlow<Map<String, Bitmap>>(emptyMap())
    val mixerIcons: StateFlow<Map<String, Bitmap>> = _mixerIcons.asStateFlow()

    private val _screenStatus = MutableStateFlow<ScreenStatus?>(null)
    val screenStatus: StateFlow<ScreenStatus?> = _screenStatus.asStateFlow()
    private val _screen = MutableStateFlow<ScreenImage?>(null)
    val screen: StateFlow<ScreenImage?> = _screen.asStateFlow()
    @Volatile private var screenRequest: WatchScreen? = null
    /** Frames decode into these in turn, so the one on screen is never overwritten. */
    private val frameBuffers = arrayOfNulls<Bitmap>(3)
    private var nextBuffer = 0

    private var connectionJob: Job? = null
    private var outgoing = Channel<ClientMessage>(Channel.UNLIMITED)
    @Volatile private var pointer: PointerChannel? = null

    /** Connects to a paired computer (no-op if already connected to it). */
    fun connect(host: Host) {
        val current = _state.value
        if (current is ConnState.Connected && current.host.fingerprint == host.fingerprint) return
        if (current is ConnState.Connecting && connectionJob?.isActive == true &&
            current.hostName == host.displayName
        ) return
        desired = host.fingerprint
        start(host.fingerprint, host.displayName, pairing = null)
    }

    /** Pairs with the computer from a scanned QR code, then stays connected. */
    fun pair(info: PairingInfo) {
        desired = info.fingerprint
        start(info.fingerprint, info.name, pairing = info)
    }

    /**
     * The computer the user chose to use; survives the app going to the
     * background so [resume] can reconnect. Null on a cold start, where the
     * computer list is shown instead.
     */
    @Volatile private var desired: String? = null

    /** Ends the connection; the user is done with this computer. */
    fun disconnect() {
        desired = null
        stop()
    }

    /** Drops the connection while the app is in the background. */
    fun suspendConnection() = stop()

    /** Reconnects to the computer in use before the app went to the background. */
    fun resume() {
        val fp = desired ?: return
        val s = _state.value
        if (s is ConnState.Connected || (s is ConnState.Connecting && connectionJob?.isActive == true)) return
        store.find(fp)?.let { connect(it) }
    }

    private fun stop() {
        val job = connectionJob
        connectionJob = null
        scope.launch { job?.cancelAndJoin() }
        _state.value = ConnState.Idle
    }

    /** Forgets a paired computer, disconnecting if it is the current one. */
    fun forget(fingerprint: String) {
        val s = _state.value
        if (s is ConnState.Connected && s.host.fingerprint == fingerprint) disconnect()
        store.remove(fingerprint)
    }

    private fun start(fingerprint: String, name: String, pairing: PairingInfo?) {
        val previous = connectionJob
        connectionJob = scope.launch {
            previous?.cancelAndJoin()
            connectionLoop(fingerprint, name, pairing)
        }
    }

    private suspend fun connectionLoop(fingerprint: String, name: String, pairing: PairingInfo?) {
        var pending = pairing
        var attempt = 0
        while (scope.isActive) {
            _state.value = ConnState.Connecting(name, retrying = attempt > 0)
            try {
                runSession(fingerprint, pending)
                attempt = 0
            } catch (e: FatalError) {
                // Keep the saved computer even when it refuses this phone:
                // pairing again replaces its token; forgetting is the user's call.
                _state.value = ConnState.Failed(e.reason, e.message.orEmpty())
                return
            } catch (e: IOException) {
                // network trouble: retry below
            } catch (e: SecurityException) {
                _state.value = ConnState.Failed(FailReason.UNREACHABLE, e.message.orEmpty())
                return
            }
            // A pairing code is single-use; later attempts use the saved token.
            if (pending != null && store.find(fingerprint) != null) pending = null
            if (pending != null) {
                _state.value = ConnState.Failed(
                    FailReason.UNREACHABLE,
                    "Couldn't reach ${pending.name}. Make sure your phone is on the same Wi-Fi.",
                )
                return
            }
            attempt++
            delay(minOf(5000L, 400L shl minOf(attempt, 4)))
        }
    }

    /** One connection: handshake, (pair), auth, then pump messages until it drops. */
    private suspend fun runSession(fingerprint: String, pairing: PairingInfo?) = coroutineScope {
        val saved = store.find(fingerprint)
        val fresh = discovery.hosts.value.firstOrNull { it.fingerprint == fingerprint }
        val address = fresh?.address ?: pairing?.host ?: saved?.address
            ?: throw FatalError(FailReason.UNPAIRED, "This computer is not paired.")
        val port = fresh?.port ?: pairing?.port ?: saved?.port ?: 0

        val socket = withContext(Dispatchers.IO) { openSocket(address, port, fingerprint) }
        // Closing the socket is the only way to unblock a pending read.
        launch { try { awaitCancellation() } finally { quietly { socket.close() } } }
        val input = DataInputStream(socket.inputStream.buffered())
        val output = DataOutputStream(socket.outputStream.buffered())
        outgoing = Channel(Channel.UNLIMITED)
        try {
            // Hello
            output.writeClientMessage(msg { setHello(hello()) })
            val ack = input.readServerMessage()
            if (!ack.hasHello()) throw IOException("expected hello")
            if (ack.hello.protocolVersion != PROTOCOL_VERSION) {
                throw FatalError(
                    FailReason.UPDATE_NEEDED,
                    if (ack.hello.protocolVersion > PROTOCOL_VERSION) "Update Relay on this phone to connect to ${ack.hello.hostName}."
                    else "Update Relay on ${ack.hello.hostName} to connect.",
                )
            }
            val os = when (ack.hello.os) {
                Os.OS_MACOS -> HostOs.MACOS
                Os.OS_WINDOWS -> HostOs.WINDOWS
                else -> HostOs.UNKNOWN
            }

            // Pair (first time only)
            var host = saved
            if (pairing != null) {
                output.writeClientMessage(msg {
                    setPair(PairRequest.newBuilder().setCode(pairing.code).setDeviceName(deviceName()))
                })
                val r = input.readServerMessage()
                if (!r.hasPair() || !r.pair.ok) {
                    throw FatalError(
                        FailReason.PAIRING_REJECTED,
                        r.pair.message.ifBlank { "Pairing was rejected. Show a new code on the computer and try again." },
                    )
                }
                host = Host(
                    fingerprint = fingerprint,
                    name = ack.hello.hostName,
                    address = address,
                    port = port,
                    tokenId = r.pair.tokenId,
                    token = r.pair.token.toByteArray(),
                    os = os,
                    customName = saved?.customName,
                )
                store.upsert(host)
            }
            val paired = host ?: throw FatalError(FailReason.UNPAIRED, "This computer is not paired.")

            // Auth
            output.writeClientMessage(msg {
                setAuth(AuthRequest.newBuilder().setTokenId(paired.tokenId)
                    .setToken(com.google.protobuf.ByteString.copyFrom(paired.token)))
            })
            val auth = input.readServerMessage()
            if (!auth.hasAuth() || !auth.auth.ok) {
                throw FatalError(
                    FailReason.UNPAIRED,
                    auth.auth.message.ifBlank { "${paired.displayName} no longer knows this phone. Scan its pairing code again." },
                )
            }
            host = paired.copy(
                name = ack.hello.hostName, address = address, port = port, os = os,
                lastUsed = System.currentTimeMillis(),
            )
            store.upsert(host)

            val channel = PointerChannel(
                this, address, auth.auth.udpPort, host.tokenId, auth.auth.sessionKey.toByteArray(),
                fallback = ::sendPointerOverTcp,
            )
            pointer = channel
            channel.start()
            _apps.value = null
            _icons.value = emptyMap()
            _displays.value = emptyList()
            // Installed apps reload per connection; their icons come from the disk cache.
            _installed.value = null
            _installedIcons.value = emptyMap()
            buttonsHeld.set(0) // the computer released everything when we left
            _state.value = ConnState.Connected(host)
            if (watchingApps) send { setWatchApps(WatchApps.newBuilder().setEnabled(true)) }
            if (watchingStats) send { setWatchStats(WatchStats.newBuilder().setEnabled(true)) }
            _mixerIcons.value = emptyMap()
            artworkId = ""
            artwork = null
            if (watchingMedia) send { setWatchMedia(WatchMedia.newBuilder().setEnabled(true)) }
            screenRequest?.let { r -> send { setWatchScreen(r) } }

            val writer = launch(Dispatchers.IO) {
                for (m in outgoing) output.writeClientMessage(m)
            }
            val pinger = launch {
                while (isActive) {
                    delay(PING_EVERY_MS)
                    send { setPing(Ping.getDefaultInstance()) }
                }
            }
            try {
                withContext(Dispatchers.IO) {
                    socket.soTimeout = READ_TIMEOUT_MS
                    while (isActive) handle(input.readServerMessage())
                }
            } finally {
                pointer = null
                channel.stop()
                writer.cancel()
                pinger.cancel()
            }
        } finally {
            outgoing.close()
            quietly { socket.close() }
        }
    }

    private fun openSocket(address: String, port: Int, fingerprint: String): SSLSocket {
        val raw = Socket()
        try {
            raw.tcpNoDelay = true
            raw.connect(InetSocketAddress(address, port), CONNECT_TIMEOUT_MS)
            raw.soTimeout = HANDSHAKE_TIMEOUT_MS
            val ssl = PinnedTls.socketFactory(fingerprint)
                .createSocket(raw, address, port, true) as SSLSocket
            ssl.startHandshake()
            return ssl
        } catch (e: javax.net.ssl.SSLHandshakeException) {
            raw.close()
            if (e.cause is java.security.cert.CertificateException ||
                e.message.orEmpty().contains("certificate", ignoreCase = true)
            ) {
                throw SecurityException("This computer's identity changed. Pair it again to be safe.")
            }
            throw e
        } catch (e: IOException) {
            raw.close()
            throw e
        }
    }

    private fun handle(m: ServerMessage) {
        when {
            m.hasVolume() -> _volume.value = Volume(m.volume.level, m.volume.muted)
            m.hasAgent() -> _inputPermission.value = m.agent.inputPermission
            m.hasApps() -> {
                val decoded = m.apps.appsList
                    .filter { !it.iconPng.isEmpty }
                    .mapNotNull { a ->
                        val bytes = a.iconPng.toByteArray()
                        BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.let { a.id to it }
                    }
                if (decoded.isNotEmpty()) _icons.value += decoded
                _displays.value = m.apps.displaysList.map { RemoteDisplay(it.id, it.name, it.primary, it.width, it.height) }
                _apps.value = m.apps.appsList.map { RemoteApp(it.id, it.name, it.title, it.active, it.displayId) }
            }
            m.hasError() -> _errors.tryEmit(m.error.message)
            m.hasClipboard() -> _clipboard.tryEmit(m.clipboard.text)
            m.hasStats() -> {
                val st = m.stats
                if (st.osName.isNotEmpty() || st.cpuName.isNotEmpty()) {
                    _systemInfo.value = SystemInfo(st.osName, st.cpuName, st.cpuCores)
                }
                _stats.value = Stats(
                    cpuPercent = st.cpuPercent,
                    memoryUsed = st.memoryUsed,
                    memoryTotal = st.memoryTotal,
                    diskUsed = st.diskUsed,
                    diskTotal = st.diskTotal,
                    uptimeSecs = st.uptimeSecs,
                    batteryPercent = st.batteryPercent,
                    charging = st.charging,
                    top = st.topList.map { ProcessUsage(it.name, it.cpuPercent, it.memoryBytes) },
                )
            }
            m.hasScreenState() -> {
                val st = m.screenState
                _screenStatus.value = ScreenStatus(
                    permission = st.permission,
                    error = st.error,
                    displays = st.displaysList.map { RemoteDisplay(it.id, it.name, it.primary, it.width, it.height) },
                    displayId = st.displayId,
                )
            }
            m.hasScreenFrame() -> onFrame(m.screenFrame)
            m.hasNowPlaying() -> {
                val n = m.nowPlaying
                if (!n.active) {
                    _nowPlaying.value = null
                    artworkId = ""
                    artwork = null
                } else {
                    if (n.artworkId != artworkId) {
                        artworkId = n.artworkId
                        val bytes = n.artwork.toByteArray()
                        artwork = if (bytes.isEmpty()) null else BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
                    }
                    _nowPlaying.value = NowPlaying(
                        title = n.title,
                        artist = n.artist,
                        album = n.album,
                        appName = n.appName,
                        playing = n.playing,
                        durationSecs = n.durationSecs,
                        elapsedSecs = n.elapsedSecs,
                        elapsedAt = android.os.SystemClock.elapsedRealtime(),
                        artwork = artwork,
                    )
                }
            }
            m.hasMixer() -> {
                val mx = m.mixer
                val decoded = mx.appsList
                    .filter { !it.iconPng.isEmpty }
                    .mapNotNull { a ->
                        val bytes = a.iconPng.toByteArray()
                        BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.let { a.id to it }
                    }
                if (decoded.isNotEmpty()) _mixerIcons.value += decoded
                _mixer.value = Mixer(
                    supported = mx.supported,
                    message = mx.message,
                    apps = mx.appsList.map { AppVolume(it.id, it.name, it.level, it.muted, it.playing) },
                )
            }
            m.hasInstalled() -> onInstalled(m.installed.appsList.map { InstalledApp(it.id, it.name) })
            m.hasInstalledIcons() -> {
                val fp = currentFingerprint() ?: return
                val decoded = m.installedIcons.iconsMap.mapNotNull { (id, png) ->
                    val bytes = png.toByteArray()
                    iconCache.put(fp, id, bytes)
                    BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.let { id to it }
                }
                _installedIcons.value += decoded
            }
        }
    }

    // ---- Commands (safe to call from the UI thread) ----

    fun move(dx: Float, dy: Float) {
        // While a button is held (a drag), moves go with the button events
        // on the control channel, so the press and release land in order.
        val udp = pointer.takeIf { buttonsHeld.get() == 0 }
        udp?.move(dx, dy) ?: send { setMove(PointerMove.newBuilder().setDx(dx).setDy(dy)) }
    }

    fun scroll(dx: Float, dy: Float) {
        pointer?.scroll(dx, dy) ?: send { setScroll(Scroll.newBuilder().setDx(dx).setDy(dy)) }
    }

    /** Buttons pressed and not released yet (drags). */
    private val buttonsHeld = AtomicInteger(0)

    fun button(button: Button, action: ButtonAction) {
        // Movement still waiting for the fast channel goes first, on the
        // control channel, so the click lands where the pointer ended up.
        pointer?.takePending()?.forEach(::sendPointerOverTcp)
        when (action) {
            ButtonAction.BUTTON_ACTION_DOWN, ButtonAction.BUTTON_ACTION_DRAG_DOWN -> buttonsHeld.incrementAndGet()
            ButtonAction.BUTTON_ACTION_UP -> buttonsHeld.updateAndGet { (it - 1).coerceAtLeast(0) }
            else -> {}
        }
        send { setButton(PointerButton.newBuilder().setButton(button).setAction(action)) }
    }

    fun text(text: String) {
        if (text.isNotEmpty()) send { setText(TextInput.newBuilder().setText(text)) }
    }

    fun key(key: Key, modifiers: Int = 0) =
        send { setKey(KeyPress.newBuilder().setKey(key).setModifiers(modifiers)) }

    fun shortcut(character: Char, modifiers: Int) =
        send { setKey(KeyPress.newBuilder().setCharacter(character.toString()).setModifiers(modifiers)) }

    fun setVolume(level: Float) {
        _volume.value = _volume.value?.copy(level = level, muted = false)
        send { setVolumeSet(VolumeSet.newBuilder().setLevel(level)) }
    }

    fun stepVolume(delta: Float) = send { setVolumeStep(VolumeStep.newBuilder().setDelta(delta)) }

    fun setMuted(muted: Boolean) {
        _volume.value = _volume.value?.copy(muted = muted)
        send { setMute(MuteSet.newBuilder().setMuted(muted)) }
    }

    /** Starts or stops app-list updates (the Apps screen is visible). */
    fun watchApps(enabled: Boolean) {
        watchingApps = enabled
        send { setWatchApps(WatchApps.newBuilder().setEnabled(enabled)) }
    }

    fun appAction(id: String, kind: AppActionKind) =
        send { setAppAction(AppAction.newBuilder().setAppId(id).setKind(kind)) }

    fun moveToDisplay(id: String, displayId: String) = send {
        setAppAction(
            AppAction.newBuilder().setAppId(id).setKind(AppActionKind.APP_ACTION_MOVE_TO_DISPLAY).setDisplayId(displayId),
        )
    }

    fun media(action: MediaAction) = send { setMedia(MediaKey.newBuilder().setAction(action)) }

    /** Starts or stops now playing and mixer updates (the media screen is visible). */
    fun watchMedia(enabled: Boolean) {
        watchingMedia = enabled
        send { setWatchMedia(WatchMedia.newBuilder().setEnabled(enabled)) }
    }

    fun setAppVolume(id: String, level: Float, muted: Boolean) {
        _mixer.value = _mixer.value?.let { mx ->
            mx.copy(apps = mx.apps.map { if (it.id == id) it.copy(level = level, muted = muted) else it })
        }
        send { setAppVolumeSet(AppVolumeSet.newBuilder().setAppId(id).setLevel(level).setMuted(muted)) }
    }

    /** Starts or stops live CPU / memory figures (the System screen is visible). */
    fun watchStats(enabled: Boolean) {
        watchingStats = enabled
        if (!enabled) _stats.value = null
        send { setWatchStats(WatchStats.newBuilder().setEnabled(enabled)) }
    }

    /**
     * Starts the live screen view of [displayId] (empty: the main screen),
     * scaled to [maxWidth] pixels; null stops it.
     */
    fun watchScreen(displayId: String?, maxWidth: Int = 1600, fps: Int = 12) {
        val request = displayId?.let {
            WatchScreen.newBuilder().setEnabled(true).setDisplayId(it).setMaxWidth(maxWidth).setMaxFps(fps).build()
        }
        screenRequest = request
        if (request == null) {
            send { setWatchScreen(WatchScreen.newBuilder().setEnabled(false)) }
            _screen.value = null
            _screenStatus.value = null
        } else {
            send { setWatchScreen(request) }
        }
    }

    /** Moves the pointer to a point of a screen, as fractions of its size. */
    fun pointerTo(displayId: String, x: Float, y: Float) =
        send { setPointerTo(PointerTo.newBuilder().setDisplayId(displayId).setX(x).setY(y)) }

    private fun onFrame(f: ScreenFrame) {
        if (screenRequest == null) return
        val bytes = f.jpeg.toByteArray()
        val reuse = frameBuffers[nextBuffer]?.takeIf { it.width == f.width && it.height == f.height }
        val options = BitmapFactory.Options().apply {
            inMutable = true
            inPreferredConfig = Bitmap.Config.RGB_565
            inBitmap = reuse
        }
        val bitmap = runCatching { BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options) }.getOrNull()
            ?: BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        if (bitmap != null) {
            frameBuffers[nextBuffer] = bitmap
            nextBuffer = (nextBuffer + 1) % frameBuffers.size
            _screen.value = ScreenImage(bitmap, f.displayId, f.seq)
        }
        // Ready for the next one: the computer waits for this.
        send { setScreenAck(ScreenAck.newBuilder().setSeq(f.seq)) }
    }

    fun power(action: PowerAction) = send { setPower(PowerCommand.newBuilder().setAction(action)) }

    /** Fetches the installed apps; icons come from the cache or the computer. */
    fun listInstalled() {
        askedForIcons = false
        send { setListInstalled(ListInstalled.newBuilder().setIcons(false)) }
    }

    fun launch(app: InstalledApp) = send { setLaunchApp(LaunchApp.newBuilder().setId(app.id)) }

    private fun currentFingerprint(): String? = (_state.value as? ConnState.Connected)?.host?.fingerprint

    /** Shows cached icons, then asks the computer only for the missing ones. */
    private fun onInstalled(apps: List<InstalledApp>) {
        _installed.value = apps
        val fp = currentFingerprint() ?: return
        val known = _installedIcons.value
        val loaded = apps.filter { it.id !in known }.mapNotNull { a ->
            iconCache.get(fp, a.id)?.let { a.id to it }
        }
        if (loaded.isNotEmpty()) _installedIcons.value = known + loaded
        if (askedForIcons) return
        askedForIcons = true
        val have = _installedIcons.value.keys.intersect(apps.map { it.id }.toSet())
        if (have.size < apps.size) {
            send { setListInstalled(ListInstalled.newBuilder().setIcons(true).addAllHaveIcons(have)) }
        }
    }

    /** Asks for the computer's clipboard; the answer arrives on [clipboard]. */
    fun requestClipboard(delayMs: Long = 0) {
        scope.launch {
            delay(delayMs)
            send { setClipboardGet(ClipboardGet.getDefaultInstance()) }
        }
    }

    /** Puts text on the computer's clipboard and pastes it (Cmd/Ctrl+V). */
    fun pasteText(text: String) = send { setClipboardSet(ClipboardSet.newBuilder().setText(text).setPaste(true)) }

    private fun sendPointerOverTcp(p: PointerPacket) {
        when {
            p.hasMove() -> send { setMove(p.move) }
            p.hasScroll() -> send { setScroll(p.scroll) }
        }
    }

    private fun send(build: ClientMessage.Builder.() -> Unit) {
        if (_state.value !is ConnState.Connected) return
        outgoing.trySend(msg(build))
    }

    private fun msg(build: ClientMessage.Builder.() -> Unit): ClientMessage =
        ClientMessage.newBuilder().setId(ids.getAndIncrement()).apply(build).build()

    private fun hello() = Hello.newBuilder()
        .setProtocolVersion(PROTOCOL_VERSION)
        .setAppVersion(BuildConfig.VERSION_NAME)
        .setDeviceName(deviceName())
        .build()

    private fun deviceName(): String {
        val model = Build.MODEL.orEmpty()
        val maker = Build.MANUFACTURER.orEmpty().replaceFirstChar { it.uppercase() }
        return if (model.startsWith(maker, ignoreCase = true)) model else "$maker $model".trim()
    }

    companion object {
        const val PROTOCOL_VERSION = 1
        private const val CONNECT_TIMEOUT_MS = 4000
        private const val HANDSHAKE_TIMEOUT_MS = 8000
        private const val READ_TIMEOUT_MS = 15000
        private const val PING_EVERY_MS = 5000L
    }
}

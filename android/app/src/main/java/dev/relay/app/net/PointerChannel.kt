package dev.relay.app.net

import dev.relay.proto.PointerMove
import dev.relay.proto.PointerPacket
import dev.relay.proto.Scroll
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetSocketAddress
import java.net.SocketTimeoutException

/**
 * Sends pointer movement and scroll over encrypted UDP, coalescing deltas so
 * a slow network never builds a backlog. If the computer stops acknowledging
 * (firewall, Wi-Fi isolation) for [FALLBACK_AFTER_MS], deltas go through
 * [fallback] (the TLS control channel) until acks return.
 */
class PointerChannel(
    private val scope: CoroutineScope,
    address: String,
    port: Int,
    tokenId: Int,
    key: ByteArray,
    private val fallback: (PointerPacket) -> Unit,
) {
    private val sealer = UdpSealer(key, tokenId)
    private val socket = DatagramSocket().apply {
        soTimeout = 1000
        connect(InetSocketAddress(address, port))
    }
    private val wake = Channel<Unit>(Channel.CONFLATED)
    private val lock = Any()
    private var moveX = 0f
    private var moveY = 0f
    private var scrollX = 0f
    private var scrollY = 0f

    @Volatile private var lastAck = 0L
    @Volatile private var unackedSince = 0L
    @Volatile private var lastProbe = 0L
    private val jobs = mutableListOf<Job>()

    /** True while UDP datagrams are being acknowledged. */
    val healthy: Boolean
        get() = unackedSince == 0L || System.currentTimeMillis() - unackedSince < FALLBACK_AFTER_MS

    fun start() {
        jobs += scope.launch { sendLoop() }
        jobs += scope.launch { ackLoop() }
        synchronized(lock) { probePending = true }
        wake.trySend(Unit) // initial probe, so the computer acks right away
    }

    fun stop() {
        jobs.forEach { it.cancel() }
        quietly { socket.close() }
    }

    fun move(dx: Float, dy: Float) {
        synchronized(lock) { moveX += dx; moveY += dy }
        wake.trySend(Unit)
    }

    fun scroll(dx: Float, dy: Float) {
        synchronized(lock) { scrollX += dx; scrollY += dy }
        wake.trySend(Unit)
    }

    private var probePending = false

    /**
     * Takes the movement not sent yet, so the caller can send it on the
     * control channel ahead of a button press (keeping the order).
     */
    fun takePending(): List<PointerPacket> = synchronized(lock) {
        buildList {
            if (moveX != 0f || moveY != 0f) {
                add(PointerPacket.newBuilder().setMove(PointerMove.newBuilder().setDx(moveX).setDy(moveY)).build())
            }
            if (scrollX != 0f || scrollY != 0f) {
                add(PointerPacket.newBuilder().setScroll(Scroll.newBuilder().setDx(scrollX).setDy(scrollY)).build())
            }
            moveX = 0f; moveY = 0f; scrollX = 0f; scrollY = 0f
        }
    }

    private suspend fun sendLoop() {
        while (scope.isActive) {
            wake.receive()
            val packets = mutableListOf<PointerPacket>()
            val probe: Boolean
            synchronized(lock) {
                if (moveX != 0f || moveY != 0f) {
                    packets += PointerPacket.newBuilder()
                        .setMove(PointerMove.newBuilder().setDx(moveX).setDy(moveY))
                        .build()
                    moveX = 0f; moveY = 0f
                }
                if (scrollX != 0f || scrollY != 0f) {
                    packets += PointerPacket.newBuilder()
                        .setScroll(Scroll.newBuilder().setDx(scrollX).setDy(scrollY))
                        .build()
                    scrollX = 0f; scrollY = 0f
                }
                probe = probePending
                probePending = false
            }
            val now = System.currentTimeMillis()
            if (healthy) {
                if (probe) sendUdp(PointerPacket.getDefaultInstance())
                packets.forEach { sendUdp(it) }
            } else {
                packets.forEach(fallback)
                // Keep probing so we switch back once UDP gets through.
                if (now - lastProbe > PROBE_EVERY_MS) {
                    lastProbe = now
                    sendUdp(PointerPacket.getDefaultInstance())
                }
            }
        }
    }

    private fun sendUdp(packet: PointerPacket) {
        val data = sealer.seal(packet.toByteArray())
        if (unackedSince == 0L) unackedSince = System.currentTimeMillis()
        quietly { socket.send(DatagramPacket(data, data.size)) }
    }

    private fun ackLoop() {
        val buf = ByteArray(16)
        while (scope.isActive && !socket.isClosed) {
            try {
                val p = DatagramPacket(buf, buf.size)
                socket.receive(p)
                if (p.length >= 1 && buf[0] == 0x01.toByte()) {
                    lastAck = System.currentTimeMillis()
                    unackedSince = 0L
                }
            } catch (_: SocketTimeoutException) {
                // loop to check cancellation
            } catch (_: Exception) {
                if (socket.isClosed) return
            }
        }
    }

    private companion object {
        const val FALLBACK_AFTER_MS = 2000L
        const val PROBE_EVERY_MS = 1500L
    }
}

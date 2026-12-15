package dev.relay.app.net

import dev.relay.proto.ClientMessage
import dev.relay.proto.ServerMessage
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.IOException

private const val MAX_FRAME = 1 shl 20

/** Length-prefixed protobuf frames (u32 big-endian length). */
fun DataInputStream.readServerMessage(): ServerMessage {
    val len = readInt()
    if (len < 0 || len > MAX_FRAME) throw IOException("bad frame length $len")
    val buf = ByteArray(len)
    readFully(buf)
    return ServerMessage.parseFrom(buf)
}

fun DataOutputStream.writeClientMessage(msg: ClientMessage) {
    val bytes = msg.toByteArray()
    writeInt(bytes.size)
    write(bytes)
    flush()
}

/** Runs [block], ignoring failures (closing sockets, best-effort sends). */
inline fun quietly(block: () -> Unit) {
    try {
        block()
    } catch (_: Exception) {
    }
}

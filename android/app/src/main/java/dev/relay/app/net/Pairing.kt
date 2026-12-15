package dev.relay.app.net

import android.net.Uri

/** Contents of the QR code shown by the desktop agent. */
data class PairingInfo(
    val host: String,
    val port: Int,
    val fingerprint: String,
    val code: String,
    val name: String,
) {
    companion object {
        /** Parses `relay://pair?host=…&port=…&fp=…&code=…&name=…`; null if invalid. */
        fun parse(raw: String): PairingInfo? {
            val uri = runCatching { Uri.parse(raw.trim()) }.getOrNull() ?: return null
            if (uri.scheme != "relay" || uri.host != "pair") return null
            val host = uri.getQueryParameter("host") ?: return null
            val port = uri.getQueryParameter("port")?.toIntOrNull() ?: return null
            val fp = uri.getQueryParameter("fp")?.lowercase() ?: return null
            val code = uri.getQueryParameter("code") ?: return null
            if (fp.length != 64 || code.length != 32) return null
            val name = uri.getQueryParameter("name").orEmpty().ifBlank { host }
            return PairingInfo(host, port, fp, code, name)
        }
    }
}

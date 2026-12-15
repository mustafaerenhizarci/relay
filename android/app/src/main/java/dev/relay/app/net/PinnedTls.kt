package dev.relay.app.net

import java.security.MessageDigest
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocketFactory
import javax.net.ssl.X509TrustManager

/**
 * TLS that trusts exactly one certificate: the one whose SHA-256 (DER)
 * fingerprint was in the pairing QR code. The pin is the computer's
 * identity, so hostname verification does not apply.
 */
object PinnedTls {
    fun socketFactory(fingerprintHex: String): SSLSocketFactory {
        val context = SSLContext.getInstance("TLS")
        context.init(null, arrayOf(PinningTrustManager(fingerprintHex.lowercase())), null)
        return context.socketFactory
    }

    fun sha256Hex(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

    private class PinningTrustManager(private val pin: String) : X509TrustManager {
        override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) =
            throw CertificateException("client certificates are not used")

        override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
            val leaf = chain.firstOrNull() ?: throw CertificateException("empty chain")
            if (sha256Hex(leaf.encoded) != pin) {
                throw CertificateException("certificate does not match the paired computer")
            }
        }

        override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
    }
}

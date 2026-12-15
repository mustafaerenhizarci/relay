package dev.relay.app.net

import java.nio.ByteBuffer
import javax.crypto.Cipher
import javax.crypto.spec.IvParameterSpec
import javax.crypto.spec.SecretKeySpec

/**
 * Seals pointer datagrams exactly like `relay_core::udp_crypto::Sealer`:
 * `token_id (u32 BE) | seq (u64 BE) | ChaCha20-Poly1305(plaintext)`, with the
 * 12-byte header as associated data and nonce = 4 zero bytes || seq.
 */
class UdpSealer(key: ByteArray, private val tokenId: Int) {
    private val keySpec = SecretKeySpec(key, "ChaCha20")
    private var seq = 0L

    @Synchronized
    fun seal(plaintext: ByteArray): ByteArray {
        seq += 1
        val header = ByteBuffer.allocate(12).putInt(tokenId).putLong(seq).array()
        val nonce = ByteBuffer.allocate(12).putInt(0).putLong(seq).array()
        val cipher = Cipher.getInstance("ChaCha20-Poly1305")
        cipher.init(Cipher.ENCRYPT_MODE, keySpec, IvParameterSpec(nonce))
        cipher.updateAAD(header)
        return header + cipher.doFinal(plaintext)
    }
}

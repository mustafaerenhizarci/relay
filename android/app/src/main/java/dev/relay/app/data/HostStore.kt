package dev.relay.app.data

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.json.JSONArray
import org.json.JSONObject
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

enum class HostOs { MACOS, WINDOWS, UNKNOWN }

/** A paired computer. `fingerprint` is its identity. */
data class Host(
    val fingerprint: String,
    val name: String,
    val address: String,
    val port: Int,
    val tokenId: Int,
    val token: ByteArray,
    val os: HostOs = HostOs.UNKNOWN,
    val lastUsed: Long = 0,
    /** Name chosen on the phone; overrides the computer's own name. */
    val customName: String? = null,
) {
    /** What the UI shows. */
    val displayName: String get() = customName?.takeIf { it.isNotBlank() } ?: name

    override fun equals(other: Any?) = other is Host && other.fingerprint == fingerprint &&
        other.address == address && other.port == port && other.name == name &&
        other.os == os && other.lastUsed == lastUsed && other.tokenId == tokenId &&
        other.customName == customName
    override fun hashCode() = fingerprint.hashCode()
}

/** Paired computers; device tokens are encrypted with an Android Keystore key. */
class HostStore(context: Context) {
    private val prefs = context.getSharedPreferences("hosts", Context.MODE_PRIVATE)
    private val _hosts = MutableStateFlow(load())
    val hosts: StateFlow<List<Host>> = _hosts.asStateFlow()

    fun upsert(host: Host) {
        val list = _hosts.value.filterNot { it.fingerprint == host.fingerprint } + host
        save(list.sortedByDescending { it.lastUsed })
    }

    fun rename(fingerprint: String, name: String?) {
        val host = find(fingerprint) ?: return
        upsert(host.copy(customName = name?.trim()?.takeIf { it.isNotEmpty() }))
    }

    fun remove(fingerprint: String) = save(_hosts.value.filterNot { it.fingerprint == fingerprint })

    fun find(fingerprint: String) = _hosts.value.firstOrNull { it.fingerprint == fingerprint }

    private fun save(list: List<Host>) {
        val json = JSONArray()
        list.forEach { h ->
            json.put(
                JSONObject()
                    .put("fp", h.fingerprint)
                    .put("name", h.name)
                    .put("address", h.address)
                    .put("port", h.port)
                    .put("tokenId", h.tokenId)
                    .put("token", encrypt(h.token))
                    .put("os", h.os.name)
                    .put("lastUsed", h.lastUsed)
                    .put("customName", h.customName ?: ""),
            )
        }
        prefs.edit().putString("list", json.toString()).apply()
        _hosts.value = list
    }

    private fun load(): List<Host> {
        val raw = prefs.getString("list", null) ?: return emptyList()
        return runCatching {
            val json = JSONArray(raw)
            (0 until json.length()).mapNotNull { i ->
                val o = json.getJSONObject(i)
                val token = decrypt(o.getString("token")) ?: return@mapNotNull null
                Host(
                    fingerprint = o.getString("fp"),
                    name = o.getString("name"),
                    address = o.getString("address"),
                    port = o.getInt("port"),
                    tokenId = o.getInt("tokenId"),
                    token = token,
                    os = runCatching { HostOs.valueOf(o.optString("os")) }.getOrDefault(HostOs.UNKNOWN),
                    lastUsed = o.optLong("lastUsed"),
                    customName = o.optString("customName").ifBlank { null },
                )
            }
        }.getOrDefault(emptyList())
    }

    private fun key(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return it }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        gen.init(
            KeyGenParameterSpec.Builder(KEY_ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return gen.generateKey()
    }

    private fun encrypt(data: ByteArray): String {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key())
        return Base64.encodeToString(cipher.iv + cipher.doFinal(data), Base64.NO_WRAP)
    }

    private fun decrypt(s: String): ByteArray? = runCatching {
        val bytes = Base64.decode(s, Base64.NO_WRAP)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, bytes, 0, 12))
        cipher.doFinal(bytes, 12, bytes.size - 12)
    }.getOrNull()

    private companion object {
        const val KEY_ALIAS = "relay_device_tokens"
    }
}

package dev.relay.app.net

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import java.io.File
import java.security.MessageDigest

/**
 * Installed-app icons on disk, per computer, so they cross the network once.
 */
class IconCache(private val root: File) {
    private fun file(fingerprint: String, id: String): File {
        val name = MessageDigest.getInstance("SHA-1").digest(id.toByteArray())
            .joinToString("") { "%02x".format(it) }
        return File(File(root, fingerprint.take(16)), "$name.png")
    }

    fun get(fingerprint: String, id: String): Bitmap? =
        file(fingerprint, id).takeIf { it.exists() }?.let { BitmapFactory.decodeFile(it.path) }

    fun put(fingerprint: String, id: String, png: ByteArray) {
        runCatching {
            val f = file(fingerprint, id)
            f.parentFile?.mkdirs()
            f.writeBytes(png)
        }
    }
}

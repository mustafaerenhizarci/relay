package dev.relay.app

import android.content.Intent
import android.os.Bundle
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.ui.Modifier
import dev.relay.app.net.ConnState
import dev.relay.app.net.PairingInfo
import dev.relay.app.ui.RelayRoot
import dev.relay.app.ui.theme.RelayTheme

class MainActivity : ComponentActivity() {
    private val app get() = application as RelayApp

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        if (savedInstanceState == null) pairFrom(intent)
        setContent {
            RelayTheme {
                // Surface provides the content color; without it, text that
                // doesn't set a color explicitly renders black on dark themes.
                Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
                    RelayRoot(app)
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        pairFrom(intent)
    }

    /** A relay://pair link (the QR code opened by the camera app) pairs right away. */
    private fun pairFrom(intent: Intent?) {
        val data = intent?.takeIf { it.action == Intent.ACTION_VIEW }?.dataString ?: return
        PairingInfo.parse(data)?.let { app.client.pair(it) }
    }

    override fun onStart() {
        super.onStart()
        app.discovery.start()
        // Back from the background: reconnect to the computer in use.
        app.client.resume()
        app.updater.check()
    }

    override fun onStop() {
        super.onStop()
        app.discovery.stop()
        if (!isChangingConfigurations) app.client.suspendConnection()
    }

    /** Phone volume keys control the computer's volume while connected. */
    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (app.client.state.value is ConnState.Connected) {
            when (keyCode) {
                KeyEvent.KEYCODE_VOLUME_UP -> { app.client.stepVolume(VOLUME_STEP); return true }
                KeyEvent.KEYCODE_VOLUME_DOWN -> { app.client.stepVolume(-VOLUME_STEP); return true }
            }
        }
        return super.onKeyDown(keyCode, event)
    }

    private companion object {
        const val VOLUME_STEP = 0.0625f
    }
}

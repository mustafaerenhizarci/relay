package dev.relay.app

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
import dev.relay.app.ui.RelayRoot
import dev.relay.app.ui.theme.RelayTheme

class MainActivity : ComponentActivity() {
    private val app get() = application as RelayApp

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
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

    override fun onStart() {
        super.onStart()
        app.discovery.start()
        // Reconnect to the last computer when returning to the app.
        val state = app.client.state.value
        if (state is ConnState.Idle || state is ConnState.Failed) {
            app.hosts.hosts.value.firstOrNull()?.let { app.client.connect(it) }
        }
    }

    override fun onStop() {
        super.onStop()
        app.discovery.stop()
        if (!isChangingConfigurations) app.client.disconnect()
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

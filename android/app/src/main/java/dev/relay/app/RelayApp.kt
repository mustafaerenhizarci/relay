package dev.relay.app

import android.app.Application
import dev.relay.app.data.HostStore
import dev.relay.app.data.Settings
import dev.relay.app.net.Discovery
import dev.relay.app.net.RelayClient

class RelayApp : Application() {
    lateinit var hosts: HostStore
        private set
    lateinit var settings: Settings
        private set
    lateinit var discovery: Discovery
        private set
    lateinit var client: RelayClient
        private set

    override fun onCreate() {
        super.onCreate()
        hosts = HostStore(this)
        settings = Settings(this)
        discovery = Discovery(this)
        client = RelayClient(hosts, discovery)
    }
}

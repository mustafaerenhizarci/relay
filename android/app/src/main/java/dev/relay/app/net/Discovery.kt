package dev.relay.app.net

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.net.Inet4Address
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.atomic.AtomicBoolean

/** A computer running the Relay agent, found via mDNS. */
data class DiscoveredHost(
    val serviceName: String,
    val address: String,
    val port: Int,
    val fingerprint: String,
)

/** Finds `_relayrc._tcp` services on the local network. */
class Discovery(context: Context) {
    private val nsd = context.getSystemService(NsdManager::class.java)
    private val _hosts = MutableStateFlow<List<DiscoveredHost>>(emptyList())
    val hosts: StateFlow<List<DiscoveredHost>> = _hosts.asStateFlow()

    private var listener: NsdManager.DiscoveryListener? = null
    private val resolveQueue = ConcurrentLinkedQueue<NsdServiceInfo>()
    private val resolving = AtomicBoolean(false)

    @Synchronized
    fun start() {
        if (listener != null) return
        val l = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(serviceType: String) {}
            override fun onDiscoveryStopped(serviceType: String) {}
            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {
                synchronized(this@Discovery) { listener = null }
            }
            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {}
            override fun onServiceFound(info: NsdServiceInfo) {
                resolveQueue.add(info)
                resolveNext()
            }
            override fun onServiceLost(info: NsdServiceInfo) {
                _hosts.value = _hosts.value.filterNot { it.serviceName == info.serviceName }
            }
        }
        listener = l
        runCatching { nsd.discoverServices(SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, l) }
            .onFailure { listener = null }
    }

    @Synchronized
    fun stop() {
        listener?.let { quietly { nsd.stopServiceDiscovery(it) } }
        listener = null
        _hosts.value = emptyList()
    }

    /** Resolves one service at a time (older NsdManager allows only one). */
    @Suppress("DEPRECATION")
    private fun resolveNext() {
        if (!resolving.compareAndSet(false, true)) return
        val info = resolveQueue.poll() ?: run { resolving.set(false); return }
        nsd.resolveService(info, object : NsdManager.ResolveListener {
            override fun onResolveFailed(serviceInfo: NsdServiceInfo, errorCode: Int) = done()
            override fun onServiceResolved(resolved: NsdServiceInfo) {
                val address = resolved.host
                val fp = resolved.attributes["fp"]?.let { String(it) }?.lowercase()
                if (address is Inet4Address && fp != null) {
                    val host = DiscoveredHost(resolved.serviceName, address.hostAddress ?: "", resolved.port, fp)
                    _hosts.value = _hosts.value.filterNot { it.serviceName == host.serviceName } + host
                }
                done()
            }
            private fun done() {
                resolving.set(false)
                resolveNext()
            }
        })
    }

    private companion object {
        const val SERVICE_TYPE = "_relayrc._tcp"
    }
}

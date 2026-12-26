package gg.polymer.frontend.system

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.wifi.WifiInfo
import android.net.wifi.WifiManager
import android.os.Handler
import android.os.Looper

/**
 * Reports the device's network to `polymer-deno`: the default network, and the signal of the Wi-Fi network
 * beneath it, which a VPN on top of the default network hides from it.
 */
object Connectivity {
    private val MAIN = Handler(Looper.getMainLooper())
    private var started = false
    private var default: NetworkCapabilities? = null
    private var rssi: Int? = null

    @JvmStatic
    fun start(context: Context) {
        MAIN.post {
            if (started) {
                return@post
            }
            started = true
            val app = context.applicationContext
            val connectivity = app.getSystemService(ConnectivityManager::class.java) ?: return@post
            val wifi = app.getSystemService(WifiManager::class.java)
            connectivity.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
                override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
                    default = capabilities
                    report(wifi)
                }

                override fun onLost(network: Network) {
                    default = null
                    report(wifi)
                }
            }, MAIN)
            val request = NetworkRequest.Builder().addTransportType(NetworkCapabilities.TRANSPORT_WIFI).build()
            connectivity.registerNetworkCallback(request, object : ConnectivityManager.NetworkCallback() {
                override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
                    rssi = (capabilities.transportInfo as? WifiInfo)?.rssi
                    report(wifi)
                }

                override fun onLost(network: Network) {
                    rssi = null
                    report(wifi)
                }
            }, MAIN)
        }
    }

    private fun report(wifi: WifiManager?) {
        val capabilities = default ?: return changed(false, false, -1, -1f)
        val kind = when {
            capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> 0
            capabilities.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> 1
            capabilities.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> 2
            else -> 3
        }
        val signal = rssi?.takeIf { kind == 0 }
        val strength = if (wifi != null && signal != null) {
            wifi.calculateSignalLevel(signal).toFloat() / wifi.maxSignalLevel
        } else {
            -1f
        }
        changed(true, capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED), kind, strength)
    }

    /** Kind is 0 for Wi-Fi, 1 for ethernet, 2 for cellular, 3 for another transport and -1 for none; strength is -1 without a signal. */
    @JvmStatic
    private external fun changed(connected: Boolean, internet: Boolean, kind: Int, strength: Float)
}

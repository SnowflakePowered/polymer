package gg.polymer.frontend.input

import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.os.Build
import android.os.Handler
import android.os.Looper

/** Reports the device's Bluetooth radio to `polymer-gui`: which protocols it offers while it is on. */
object Bluetooth {
    private val MAIN = Handler(Looper.getMainLooper())
    private var receiver: BroadcastReceiver? = null

    @JvmStatic
    fun start(context: Context) {
        MAIN.post {
            if (receiver != null) {
                return@post
            }
            val app = context.applicationContext
            val changed = object : BroadcastReceiver() {
                override fun onReceive(context: Context, intent: Intent) = report(app)
            }
            receiver = changed
            app.registerReceiver(changed, IntentFilter(BluetoothAdapter.ACTION_STATE_CHANGED))
            report(app)
        }
    }

    private fun report(context: Context) {
        val features = context.packageManager
        val on = context.getSystemService(BluetoothManager::class.java)?.adapter?.isEnabled == true
        changed(
            on && features.hasSystemFeature(PackageManager.FEATURE_BLUETOOTH_LE),
            on && features.hasSystemFeature(PackageManager.FEATURE_BLUETOOTH),
            Build.MODEL,
        )
    }

    @JvmStatic
    private external fun changed(le: Boolean, edr: Boolean, name: String)
}

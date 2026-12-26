package gg.polymer.guest

import android.content.ComponentName
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.content.pm.ProviderInfo
import android.util.Log
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Proxy


internal object GuestPackageManager {
    private const val TAG = "PolymerGuest"

    @Suppress("DEPRECATION")
    private val SIGNATURES = PackageManager.GET_SIGNATURES or PackageManager.GET_SIGNING_CERTIFICATES

    @Suppress("DEPRECATION")
    fun install(pm: PackageManager, host: String, signer: String?, provider: ProviderInfo?) {
        val thread = Class.forName("android.app.ActivityThread")
        val original = thread.getMethod("getPackageManager").invoke(null)!!
        val installed = signer?.let {
            try {
                pm.getPackageInfo(it, SIGNATURES)
            } catch (e: PackageManager.NameNotFoundException) {
                Log.w(TAG, "installed $it not found")
                null
            }
        }
        fun PackageInfo.adopt(from: PackageInfo) {
            signatures = from.signatures
            signingInfo = from.signingInfo
        }
        val manager = Proxy.newProxyInstance(original.javaClass.classLoader, original.javaClass.interfaces) { _, method, args ->
            val component = args?.getOrNull(0) as? ComponentName
            if (method.name == "getProviderInfo" && component?.packageName in setOf(host, provider?.packageName) && component?.className == provider?.name) {
                return@newProxyInstance provider
            }
            val result = try {
                method.invoke(original, *(args ?: emptyArray()))
            } catch (e: InvocationTargetException) {
                throw e.cause ?: e
            }
            val info = result as? PackageInfo
            val flags = (args?.getOrNull(1) as? Number)?.toLong() ?: 0L
            if (installed != null && info != null && info.packageName == host && method.name.startsWith("getPackageInfo") &&
                flags and SIGNATURES.toLong() != 0L
            ) {
                info.adopt(installed)
            }
            result
        }
        thread.getDeclaredField("sPackageManager").apply { isAccessible = true }.set(null, manager)
        if (installed != null) {
            @Suppress("DEPRECATION")
            for (flags in intArrayOf(PackageManager.GET_SIGNATURES, PackageManager.GET_SIGNING_CERTIFICATES)) {
                pm.getPackageInfo(host, flags).adopt(installed)
            }
        }
    }
}

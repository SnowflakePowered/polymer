package gg.polymer.guest

import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.util.Log
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Proxy


internal object GuestPackageManager {
    private const val TAG = "PolymerGuest"

    @Suppress("DEPRECATION")
    private val SIGNATURES = PackageManager.GET_SIGNATURES or PackageManager.GET_SIGNING_CERTIFICATES

    @Suppress("DEPRECATION")
    fun install(pm: PackageManager, host: String, guest: String) {
        val thread = Class.forName("android.app.ActivityThread")
        val original = thread.getMethod("getPackageManager").invoke(null)!!
        val installed = try {
            pm.getPackageInfo(guest, SIGNATURES).also {
                Log.i(TAG, "installed $guest signatures=${it.signatures?.size} signingInfo=${it.signingInfo != null}")
            }
        } catch (e: PackageManager.NameNotFoundException) {
            Log.w(TAG, "installed $guest not found")
            return
        }
        val manager = Proxy.newProxyInstance(original.javaClass.classLoader, original.javaClass.interfaces) { _, method, args ->
            val result = try {
                method.invoke(original, *(args ?: emptyArray()))
            } catch (e: InvocationTargetException) {
                throw e.cause ?: e
            }
            val info = result as? PackageInfo
            val flags = (args?.getOrNull(1) as? Number)?.toLong() ?: 0L
            if (method.name.startsWith("getPackageInfo")) {
                Log.i(TAG, "${method.name} ${info?.packageName} signatures=${info?.signatures?.size} flags=$flags")
            }
            if (info != null && info.packageName == host && method.name.startsWith("getPackageInfo") &&
                flags and SIGNATURES.toLong() != 0L
            ) {
                info.signatures = installed.signatures
                info.signingInfo = installed.signingInfo
            }
            result
        }
        thread.getDeclaredField("sPackageManager").apply { isAccessible = true }.set(null, manager)
        Log.i(TAG, "package manager proxy installed for $guest over ${original.javaClass.name}")
    }
}

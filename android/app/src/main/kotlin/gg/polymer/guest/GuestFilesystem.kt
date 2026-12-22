package gg.polymer.guest

import android.util.Log
import kotlin.concurrent.thread

internal object GuestFilesystem {
    private val INTERNAL = arrayOf("/data/user/0/gg.polymer", "/data/data/gg.polymer")
    private val EXTERNAL = arrayOf(
        "/storage/emulated/0/Android/data/gg.polymer",
        "/sdcard/Android/data/gg.polymer",
        "/storage/self/primary/Android/data/gg.polymer",
    )
    private val EXCLUDED = arrayOf("/vfs", "/files/plugins", "/files/guests/guest0.properties", "/code_cache", "/lib")
    private val LIBRARIES = arrayOf("/libjavacore.so", "/libopenjdk.so", "/libsqlite.so")

    /** Routes the guest's identity directories into the VFS at [endpoint], as `/android/data` and `/android/external`. */
    fun install(library: String, endpoint: String?, socket: String?, pluginLibraries: String) {
        System.load(library)
        val from = INTERNAL + EXTERNAL
        val to = Array(from.size) { if (it < INTERNAL.size) "$endpoint/android/data" else "$endpoint/android/external" }
        configure(from, to, EXCLUDED, endpoint, socket, LIBRARIES + pluginLibraries)
        thread(isDaemon = true, name = "polymer-vfs-report") {
            try {
                while (true) {
                    val (rewritten, remote, excluded) = counters()
                    Log.i("polymer", "vfs rewritten $rewritten remote $remote excluded $excluded")
                    Thread.sleep(5000)
                }
            } catch (_: InterruptedException) {
            }
        }
    }

    @JvmStatic
    private external fun configure(
        from: Array<String>,
        to: Array<String>,
        excluded: Array<String>,
        endpoint: String?,
        socket: String?,
        libraries: Array<String>,
    )

    @JvmStatic
    external fun counters(): LongArray
}

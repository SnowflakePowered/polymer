package gg.polymer.frontend.guest

import android.os.Process

internal object GuestFilesystem {
    /** The user this process runs as: Android gives each user a range of this many UIDs. */
    private val USER = Process.myUid() / 100_000
    private val INTERNAL = arrayOf("/data/user/$USER/${GuestSlot.HOST_PACKAGE}", "/data/data/${GuestSlot.HOST_PACKAGE}")
    private val EXTERNAL = arrayOf(
        "/storage/emulated/$USER/Android/data/${GuestSlot.HOST_PACKAGE}",
        "/sdcard/Android/data/${GuestSlot.HOST_PACKAGE}",
        "/storage/self/primary/Android/data/${GuestSlot.HOST_PACKAGE}",
    )
    /** Polymer's own files in its data directory, which the guest reads as they are. */
    private val EXCLUDED = INTERNAL.flatMap { root ->
        listOf("/vfs", "/files/plugins", "/files/guests", "/code_cache", "/lib").map { root + it }
    }.toTypedArray()
    private val LIBRARIES = arrayOf("/libjavacore.so", "/libopenjdk.so", "/libopenjdkjvm.so", "/libsqlite.so")

    /** Routes the guest's identity directories into the VFS at [endpoint], as `/android/data` and `/android/external`. */
    fun install(library: String, endpoint: String, socket: String, pluginLibraries: String) {
        System.load(library)
        val from = INTERNAL + EXTERNAL
        val to = Array(from.size) { if (it < INTERNAL.size) "$endpoint/android/data" else "$endpoint/android/external" }
        configure(from, to, EXCLUDED, endpoint, socket, LIBRARIES + pluginLibraries)
    }

    @JvmStatic
    private external fun configure(
        from: Array<String>,
        to: Array<String>,
        excluded: Array<String>,
        endpoint: String,
        socket: String,
        libraries: Array<String>,
    )
}

package gg.polymer.guest

internal object GuestFilesystem {
    private val INTERNAL = arrayOf("/data/user/0/${GuestSlot.HOST_PACKAGE}", "/data/data/${GuestSlot.HOST_PACKAGE}")
    private val EXTERNAL = arrayOf(
        "/storage/emulated/0/Android/data/${GuestSlot.HOST_PACKAGE}",
        "/sdcard/Android/data/${GuestSlot.HOST_PACKAGE}",
        "/storage/self/primary/Android/data/${GuestSlot.HOST_PACKAGE}",
    )
    private val EXCLUDED = arrayOf("/vfs", "/files/plugins", "/files/guests", "/code_cache", "/lib")
    private val LIBRARIES = arrayOf("/libjavacore.so", "/libopenjdk.so", "/libsqlite.so")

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

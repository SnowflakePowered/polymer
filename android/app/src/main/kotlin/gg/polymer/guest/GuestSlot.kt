package gg.polymer.guest

import android.app.Activity
import android.app.ActivityManager
import android.app.Application
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.ApplicationInfo
import android.os.Process
import gg.polymer.plugin.PluginManifest
import gg.polymer.plugin.PluginPackage
import java.io.File
import java.io.IOException
import java.util.Properties

class GuestSlot private constructor(private val index: Int, filesDir: File) {
    private val config = File(filesDir, "guests/guest$index.properties")

    /** Starts [target] in this slot, restarting its process unless it already hosts this assignment. */
    fun launch(
        from: Context,
        plugin: PluginPackage,
        manifest: PluginManifest,
        target: ActivityInfo,
        request: Intent,
        session: String,
        endpoint: String,
        socket: String,
        ipc: String,
        graphics: Int,
        scripts: String?,
    ): Boolean {
        val assignment = Properties().apply {
            plugin.store(this)
            manifest.applicationClass?.let { setProperty(KEY_APPLICATION, it) }
            setProperty(KEY_ENDPOINT, endpoint)
            setProperty(KEY_SOCKET, socket)
            setProperty(KEY_SESSION, session)
            setProperty(KEY_IPC, ipc)
            setProperty(KEY_GRAPHICS, graphics.toString())
            scripts?.let { setProperty(KEY_SCRIPTS, it) }
        }
        val restart = assignment != read()
        if (restart) {
            stop(from)
            write(assignment)
        }
        val routed = route(from, request, target)
        if (from !is Activity) {
            routed.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        from.startActivity(routed)
        return restart
    }

    fun route(context: Context, intent: Intent, target: ActivityInfo): Intent =
        intent.setClassName(context, "gg.polymer.guest.Stub$index${STUBS[target.launchMode]}")
            .putExtra(EXTRA_ACTIVITY, target.name)
            .putExtra(EXTRA_THEME, target.themeResource)

    fun stop(context: Context) {
        val process = context.packageName + PROCESS_SUFFIX + index
        context.getSystemService(ActivityManager::class.java).runningAppProcesses.orEmpty()
            .filter { it.processName == process }
            .forEach { Process.killProcess(it.pid) }
    }

    val plugin: PluginPackage get() = PluginPackage.load(read())

    val applicationClass: String? get() = read().getProperty(KEY_APPLICATION)

    val endpoint: String? get() = read().getProperty(KEY_ENDPOINT)

    val socket: String? get() = read().getProperty(KEY_SOCKET)

    val session: String? get() = read().getProperty(KEY_SESSION)

    val ipc: String? get() = read().getProperty(KEY_IPC)

    /** The directory of the plugin's hook scripts, or null when it runs none. */
    val scripts: String? get() = read().getProperty(KEY_SCRIPTS)

    /** The class of the graphics hook the guest's screens are announced with. */
    val graphics: Int get() = read().getProperty(KEY_GRAPHICS).toInt()

    private fun read(): Properties = Properties().apply {
        if (config.isFile) {
            try {
                config.inputStream().use(::load)
            } catch (e: IOException) {
                throw IllegalStateException("cannot read $config", e)
            }
        }
    }

    private fun write(properties: Properties) {
        val dir = config.parentFile!!
        if (!dir.isDirectory && !dir.mkdirs()) {
            throw IOException("cannot create $dir")
        }
        config.outputStream().use { properties.store(it, null) }
    }

    companion object {
        const val HOST_PACKAGE = "gg.polymer"
        const val EXTRA_ACTIVITY = "gg.polymer.guest.ACTIVITY"
        const val EXTRA_THEME = "gg.polymer.guest.THEME"

        private const val PROCESS_SUFFIX = ":guest"
        private const val KEY_APPLICATION = "application"
        private const val KEY_ENDPOINT = "vfs.endpoint"
        private const val KEY_SOCKET = "vfs.socket"
        private const val KEY_SESSION = "session"
        private const val KEY_IPC = "ipc.directory"
        private const val KEY_GRAPHICS = "graphics"
        private const val KEY_SCRIPTS = "scripts"
        private val STUBS = arrayOf("Standard", "SingleTop", "SingleTask", "SingleInstance")

        @JvmStatic
        fun of(context: Context, index: Int) = GuestSlot(index, context.filesDir)

        fun forProcess(info: ApplicationInfo): GuestSlot? {
            val process = Application.getProcessName()
            val at = process.lastIndexOf(PROCESS_SUFFIX)
            if (at < 0) {
                return null
            }
            return GuestSlot(process.substring(at + PROCESS_SUFFIX.length).toInt(), File(info.dataDir, "files"))
        }
    }
}

package gg.polymer.guest

import android.app.Activity
import android.app.ActivityManager
import android.app.Application
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.ApplicationInfo
import android.os.Process
import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption

class GuestSlot private constructor(private val index: Int, filesDir: File) {
    private val record = File(filesDir, record(index))

    /** What the slot hosts, as its last launch recorded it. */
    internal val assignment: GuestAssignment by lazy {
        try {
            GuestAssignment.parse(record.readText())
        } catch (e: IOException) {
            throw IllegalStateException("cannot read $record", e)
        }
    }

    /** Starts [target] in a new process for this slot, which then hosts [assignment]. */
    internal fun launch(from: Context, assignment: GuestAssignment, target: ActivityInfo, request: Intent) {
        stop(from)
        write(assignment.json())
        val routed = route(request, target)
        if (from !is Activity) {
            routed.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        from.startActivity(routed)
    }

    fun route(intent: Intent, target: ActivityInfo): Intent =
        intent.setClassName(HOST_PACKAGE, "$STUB$index${STUBS[target.launchMode]}")
            .putExtra(EXTRA_ACTIVITY, target.name)
            .putExtra(EXTRA_THEME, target.themeResource)

    /** Finishes the slot's activities, for one of which Android would start its killed process again. */
    fun finish(context: Context) = context.getSystemService(ActivityManager::class.java).appTasks
        .filter { it.taskInfo.baseIntent.component?.className?.startsWith("$STUB$index") == true }
        .forEach { it.finishAndRemoveTask() }

    fun stop(context: Context) {
        finish(context)
        val process = context.packageName + PROCESS_SUFFIX + index
        context.getSystemService(ActivityManager::class.java).runningAppProcesses.orEmpty()
            .filter { it.processName == process }
            .forEach { Process.killProcess(it.pid) }
    }

    private fun write(json: String) {
        val dir = record.parentFile!!
        if (!dir.isDirectory && !dir.mkdirs()) {
            throw IOException("cannot create $dir")
        }
        val staging = File(dir, "${record.name}.tmp")
        staging.writeText(json)
        Files.move(staging.toPath(), record.toPath(), StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE)
    }

    companion object {
        const val HOST_PACKAGE = "gg.polymer"
        const val EXTRA_ACTIVITY = "gg.polymer.guest.ACTIVITY"
        const val EXTRA_THEME = "gg.polymer.guest.THEME"

        private const val STUB = "gg.polymer.guest.Stub"
        private const val PROCESS_SUFFIX = ":guest"
        private val STUBS = arrayOf("Standard", "SingleTop", "SingleTask", "SingleInstance")

        /** The record of slot [index]'s assignment, relative to the host's data directory's `files`. */
        fun record(index: Int) = "guests/guest$index.json"

        @JvmStatic
        fun of(context: Context, index: Int) = GuestSlot(index, context.filesDir)

        /** The slot this process hosts, once [forProcess] found it. */
        @Volatile
        var current: GuestSlot? = null
            private set

        fun forProcess(info: ApplicationInfo): GuestSlot? {
            val process = Application.getProcessName()
            val at = process.lastIndexOf(PROCESS_SUFFIX)
            if (at < 0) {
                return null
            }
            return GuestSlot(process.substring(at + PROCESS_SUFFIX.length).toInt(), File(info.dataDir, "files"))
                .also { current = it }
        }
    }
}

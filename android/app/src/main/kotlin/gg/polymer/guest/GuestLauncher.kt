package gg.polymer.guest

import android.app.ActivityManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import gg.polymer.guest.GuestAssignment.Companion.text
import gg.polymer.plugin.PluginPackage
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/** Entry points for `polymer-platform-android`. */
internal object GuestLauncher {
    /** Starts the activity [launch] names in [slot]. */
    @JvmStatic
    fun launch(context: Context, slot: Int, launch: String) {
        val launched = JSONObject(launch)
        val apk = launched.getString("apk")
        val activity = launched.getString("activity")
        val plugin = PluginPackage.of(context, "guest$slot", File(apk))
        val manifest = plugin.manifest(context.packageManager)
        val target = requireNotNull(manifest.activity(activity)) { "$activity is not declared by $apk" }
        val request = Intent(launched.text("action") ?: Intent.ACTION_MAIN, launched.text("data")?.let(Uri::parse))
        val values = launched.getJSONObject("extras")
        for (key in values.keys()) {
            when (val value = values.get(key)) {
                is Boolean -> request.putExtra(key, value)
                is Int -> request.putExtra(key, value)
                is Long -> request.putExtra(key, value)
                is JSONArray -> request.putExtra(key, Array(value.length(), value::getString))
                else -> request.putExtra(key, value.toString())
            }
        }
        val assignment = GuestAssignment(
            plugin,
            manifest.applicationClass,
            launched.getString("session"),
            launched.getString("endpoint"),
            launched.getString("socket"),
            launched.getString("ipc"),
            launched.getString("hello"),
            launched.getInt("graphics"),
            launched.text("scripts"),
            launched.getBoolean("adoptPackageId"),
            launched.getBoolean("bypassLicenseCheck"),
        )
        GuestSlot.of(context, slot).launch(context, assignment, target, request)
    }

    /** Finishes the activities of [slot], before its process is killed. */
    @JvmStatic
    fun finish(context: Context, slot: Int) = GuestSlot.of(context, slot).finish(context)

    /** The name, version name and base APK of the first of [packages] that is installed, or null. */
    @JvmStatic
    fun installed(context: Context, packages: Array<String>): Array<String>? = packages.firstNotNullOfOrNull { name ->
        try {
            val info = context.packageManager.getPackageInfo(name, 0)
            arrayOf(name, info.versionName.orEmpty(), info.applicationInfo!!.sourceDir)
        } catch (_: PackageManager.NameNotFoundException) {
            null
        }
    }

    /** The recorded reason and status of [pid]'s exit, or null before the system records it. */
    @JvmStatic
    fun exit(context: Context, pid: Int): IntArray? = context.getSystemService(ActivityManager::class.java)
        .getHistoricalProcessExitReasons(null, pid, 1)
        .firstOrNull()
        ?.let { intArrayOf(it.reason, it.status) }
}

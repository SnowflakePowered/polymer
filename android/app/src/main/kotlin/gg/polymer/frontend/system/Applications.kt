package gg.polymer.frontend.system

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.LauncherActivityInfo
import android.content.pm.LauncherApps
import android.os.Handler
import android.os.Looper
import android.os.Process
import android.os.UserHandle
import android.os.UserManager
import org.json.JSONArray
import org.json.JSONObject

object Applications : LauncherApps.Callback() {
    private lateinit var launcher: LauncherApps
    private lateinit var users: UserManager

    @Synchronized fun start(app: Context) {
        if (::launcher.isInitialized) return
        users = checkNotNull(app.getSystemService(UserManager::class.java))
        launcher = checkNotNull(app.getSystemService(LauncherApps::class.java))
        launcher.registerCallback(this, Handler(Looper.getMainLooper()))
    }

    override fun onPackageAdded(name: String, user: UserHandle) = Home.emit("applicationschanged")
    override fun onPackageRemoved(name: String, user: UserHandle) = Home.emit("applicationschanged")
    override fun onPackageChanged(name: String, user: UserHandle) = Home.emit("applicationschanged")
    override fun onPackagesAvailable(names: Array<String>, user: UserHandle, replacing: Boolean) = Home.emit("applicationschanged")
    override fun onPackagesUnavailable(names: Array<String>, user: UserHandle, replacing: Boolean) = Home.emit("applicationschanged")

    private fun entries(app: Context, user: UserHandle, name: String? = null) =
        launcher.getActivityList(name, user).filter {
            it.componentName.packageName != app.packageName &&
                it.componentName.className != "android.app.AppDetailsActivity" && it.applicationInfo.enabled
        }

    fun list(app: Context): JSONArray {
        val result = JSONArray()
        for (user in launcher.profiles) {
            val profile = users.getSerialNumberForUser(user)
            if (profile < 0) continue
            for (entry in entries(app, user)) result.put(describe(entry, profile))
        }
        return result
    }

    private fun describe(entry: LauncherActivityInfo, profile: Long) = JSONObject()
        .put("packageName", entry.componentName.packageName)
        .put("activityName", entry.componentName.className)
        .put("profileId", profile)
        .put("label", entry.label.toString())
        .put("icon", Home.icon(entry.getBadgedIcon(0)))
        .put("system", entry.applicationInfo.flags and ApplicationInfo.FLAG_SYSTEM != 0)

    fun launch(app: Context, args: JSONObject, details: Boolean) {
        val user = checkNotNull(users.getUserForSerialNumber(args.getLong("profileId")))
        val name = args.getString("packageName")
        val component = ComponentName(name, args.getString("activityName"))
        require(entries(app, user, name).any { it.componentName == component }) { "Application unavailable" }
        if (details) {
            launcher.startAppDetailsActivity(component, user, null, null)
            return
        }
        if (args.isNull("intent")) {
            launcher.startMainActivity(component, user, null, null)
            return
        }
        require(user == Process.myUserHandle()) { "Custom intents require the current profile" }
        val intent = Intent.parseUri(args.getString("intent"), Intent.URI_INTENT_SCHEME)
        require(intent.selector == null && (intent.component?.packageName ?: name) == name)
        intent.setPackage(name)
        intent.flags = Intent.FLAG_ACTIVITY_NEW_TASK
        val activity = checkNotNull(intent.resolveActivityInfo(app.packageManager, 0))
        require(activity.exported && activity.packageName == name)
        app.startActivity(intent)
    }
}

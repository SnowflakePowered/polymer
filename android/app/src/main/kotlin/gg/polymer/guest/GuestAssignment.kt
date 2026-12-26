package gg.polymer.guest

import gg.polymer.plugin.PluginPackage
import org.json.JSONObject

/** What a guest slot hosts: the plugin it runs, and where the session keeps its files, sockets and scripts. */
internal class GuestAssignment(
    val plugin: PluginPackage,
    val applicationClass: String?,
    val session: String,
    val endpoint: String,
    val socket: String,
    val ipc: String,
    /** The socket the launcher learns the guest process's PID from. */
    val hello: String,
    /** The class of the graphics hook the guest's screens are announced with. */
    val graphics: Int,
    /** The directory of the plugin's hook scripts, or null when it runs none. */
    val scripts: String?,
    val adoptPackageId: Boolean,
    val bypassLicenseCheck: Boolean,
) {
    fun json(): String = JSONObject()
        .put("plugin", plugin.json())
        .put("application", applicationClass)
        .put("session", session)
        .put("endpoint", endpoint)
        .put("socket", socket)
        .put("ipc", ipc)
        .put("hello", hello)
        .put("graphics", graphics)
        .put("scripts", scripts)
        .put("adoptPackageId", adoptPackageId)
        .put("bypassLicenseCheck", bypassLicenseCheck)
        .toString()

    companion object {
        fun parse(json: String): GuestAssignment = JSONObject(json).run {
            GuestAssignment(
                PluginPackage.parse(getJSONObject("plugin")),
                text("application"),
                getString("session"),
                getString("endpoint"),
                getString("socket"),
                getString("ipc"),
                getString("hello"),
                getInt("graphics"),
                text("scripts"),
                optBoolean("adoptPackageId"),
                optBoolean("bypassLicenseCheck"),
            )
        }

        /** The string at [name], or null when it is absent or null. */
        fun JSONObject.text(name: String): String? = if (isNull(name)) null else getString(name)
    }
}

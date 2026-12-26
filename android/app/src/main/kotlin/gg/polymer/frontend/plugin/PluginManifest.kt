package gg.polymer.frontend.plugin

import android.content.pm.ActivityInfo
import android.content.pm.PackageInfo
import android.content.pm.ProviderInfo

class PluginManifest internal constructor(private val info: PackageInfo) {
    private val activities = info.activities.orEmpty().associateBy { it.name }

    val packageName: String? get() = info.packageName

    val applicationClass: String? get() = info.applicationInfo?.className

    fun activity(name: String): ActivityInfo? = activities[name]

    fun provider(name: String): ProviderInfo? = info.providers?.find { it.name == name }
}

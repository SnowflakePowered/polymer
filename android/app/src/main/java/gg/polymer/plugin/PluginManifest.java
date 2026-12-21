package gg.polymer.plugin;

import android.content.pm.ActivityInfo;
import android.content.pm.PackageInfo;

import java.util.HashMap;
import java.util.Map;

public final class PluginManifest {
    private final PackageInfo info;
    private final Map<String, ActivityInfo> activities = new HashMap<>();

    PluginManifest(PackageInfo info) {
        this.info = info;
        if (info.activities != null) {
            for (ActivityInfo activity : info.activities) {
                activities.put(activity.name, activity);
            }
        }
    }

    public String packageName() {
        return info.packageName;
    }

    public String applicationClass() {
        return info.applicationInfo == null ? null : info.applicationInfo.className;
    }

    public ActivityInfo activity(String name) {
        return activities.get(name);
    }
}

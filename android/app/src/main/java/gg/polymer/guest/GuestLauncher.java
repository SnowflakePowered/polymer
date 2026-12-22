package gg.polymer.guest;

import android.app.ActivityManager;
import android.app.ApplicationExitInfo;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.net.Uri;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.File;
import java.util.Iterator;
import java.util.List;
import java.util.Objects;

import gg.polymer.plugin.PluginManifest;
import gg.polymer.plugin.PluginPackage;

/** Entry points for {@code polymer-platform-android}. */
final class GuestLauncher {
    private GuestLauncher() {
    }

    static boolean launch(Context context, int slot, String session, String apk, String activity, String action, String data,
                          String extras, String endpoint, String socket, String ipc, int graphics, String scripts) throws Exception {
        PluginPackage plugin = PluginPackage.of(context, "guest" + slot, new File(apk));
        PluginManifest manifest = plugin.manifest(context.getPackageManager());
        ActivityInfo target = manifest.activity(activity);
        if (target == null) {
            throw new IllegalArgumentException(activity + " is not declared by " + apk);
        }
        Intent request = new Intent(action == null ? Intent.ACTION_MAIN : action, data == null ? null : Uri.parse(data));
        JSONObject values = new JSONObject(extras);
        for (Iterator<String> keys = values.keys(); keys.hasNext(); ) {
            String key = keys.next();
            Object value = values.get(key);
            if (value instanceof Boolean) {
                request.putExtra(key, (Boolean) value);
            } else if (value instanceof Integer) {
                request.putExtra(key, (Integer) value);
            } else if (value instanceof Long) {
                request.putExtra(key, (Long) value);
            } else if (value instanceof JSONArray) {
                JSONArray array = (JSONArray) value;
                String[] texts = new String[array.length()];
                for (int i = 0; i < texts.length; i++) {
                    texts[i] = array.getString(i);
                }
                request.putExtra(key, texts);
            } else {
                request.putExtra(key, value.toString());
            }
        }
        return GuestSlot.of(context, slot).launch(context, plugin, manifest, target, request, session, endpoint, socket, ipc, graphics, scripts);
    }

    /** The name, version name and base APK of the first of {@code packages} that is installed, or null. */
    static String[] installed(Context context, String[] packages) {
        PackageManager pm = context.getPackageManager();
        for (String name : packages) {
            try {
                PackageInfo info = pm.getPackageInfo(name, 0);
                return new String[] {name, Objects.toString(info.versionName, ""), info.applicationInfo.sourceDir};
            } catch (PackageManager.NameNotFoundException ignored) {
            }
        }
        return null;
    }

    /** The recorded reason and status of {@code pid}'s exit, or null before the system records it. */
    static int[] exit(Context context, int pid) {
        ActivityManager am = Objects.requireNonNull(context.getSystemService(ActivityManager.class));
        List<ApplicationExitInfo> exits = am.getHistoricalProcessExitReasons(null, pid, 1);
        if (exits.isEmpty()) {
            return null;
        }
        return new int[]{exits.get(0).getReason(), exits.get(0).getStatus()};
    }
}

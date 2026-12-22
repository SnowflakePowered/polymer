package gg.polymer.guest;

import android.app.Activity;
import android.app.ActivityManager;
import android.app.Application;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.content.pm.ApplicationInfo;
import android.os.Process;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.Objects;
import java.util.Properties;

import gg.polymer.plugin.PluginManifest;
import gg.polymer.plugin.PluginPackage;

public final class GuestSlot {
    static final String HOST_PACKAGE = "gg.polymer";
    static final String EXTRA_ACTIVITY = "gg.polymer.guest.ACTIVITY";
    static final String EXTRA_THEME = "gg.polymer.guest.THEME";

    private static final String PROCESS_SUFFIX = ":guest";
    private static final String KEY_APPLICATION = "application";
    private static final String KEY_ENDPOINT = "vfs.endpoint";
    private static final String KEY_SOCKET = "vfs.socket";
    private static final String KEY_SESSION = "session";
    private static final String KEY_IPC = "ipc.directory";
    private static final String KEY_GRAPHICS = "graphics";
    private static final String KEY_SCRIPTS = "scripts";
    private static final String[] STUBS = {"Standard", "SingleTop", "SingleTask", "SingleInstance"};

    private final int index;
    private final File config;

    private GuestSlot(int index, File filesDir) {
        this.index = index;
        this.config = new File(filesDir, "guests/guest" + index + ".properties");
    }

    public static GuestSlot of(Context context, int index) {
        return new GuestSlot(index, context.getFilesDir());
    }

    static GuestSlot forProcess(ApplicationInfo info) {
        String process = Application.getProcessName();
        int at = process.lastIndexOf(PROCESS_SUFFIX);
        if (at < 0) {
            return null;
        }
        return new GuestSlot(Integer.parseInt(process.substring(at + PROCESS_SUFFIX.length())), new File(info.dataDir, "files"));
    }

    /** Starts {@code target} in this slot, restarting its process unless it already hosts this assignment. */
    boolean launch(Context from, PluginPackage plugin, PluginManifest manifest, ActivityInfo target, Intent request, String session, String endpoint, String socket,
                   String ipc, int graphics, String scripts) throws IOException {
        Properties assignment = new Properties();
        plugin.store(assignment);
        String application = manifest.applicationClass();
        if (application != null) {
            assignment.setProperty(KEY_APPLICATION, application);
        }
        assignment.setProperty(KEY_ENDPOINT, endpoint);
        assignment.setProperty(KEY_SOCKET, socket);
        assignment.setProperty(KEY_SESSION, session);
        assignment.setProperty(KEY_IPC, ipc);
        assignment.setProperty(KEY_GRAPHICS, Integer.toString(graphics));
        if (scripts != null) {
            assignment.setProperty(KEY_SCRIPTS, scripts);
        }
        boolean restart = !assignment.equals(read());
        if (restart) {
            stop(from);
            write(assignment);
        }
        Intent routed = route(from, request, target);
        if (!(from instanceof Activity)) {
            routed.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        }
        from.startActivity(routed);
        return restart;
    }

    Intent route(Context context, Intent intent, ActivityInfo target) {
        return intent.setClassName(context, "gg.polymer.guest.Stub" + index + STUBS[target.launchMode])
                .putExtra(EXTRA_ACTIVITY, target.name)
                .putExtra(EXTRA_THEME, target.getThemeResource());
    }

    public void stop(Context context) {
        String process = context.getPackageName() + PROCESS_SUFFIX + index;
        ActivityManager am = Objects.requireNonNull(context.getSystemService(ActivityManager.class));
        for (ActivityManager.RunningAppProcessInfo info : am.getRunningAppProcesses()) {
            if (info.processName.equals(process)) {
                Process.killProcess(info.pid);
            }
        }
    }

    PluginPackage plugin() {
        return PluginPackage.load(read());
    }

    String applicationClass() {
        return read().getProperty(KEY_APPLICATION);
    }

    String endpoint() {
        return read().getProperty(KEY_ENDPOINT);
    }

    String socket() {
        return read().getProperty(KEY_SOCKET);
    }

    String session() {
        return read().getProperty(KEY_SESSION);
    }

    String ipc() {
        return read().getProperty(KEY_IPC);
    }

    /** The directory of the plugin's hook scripts, or null when it runs none. */
    String scripts() {
        return read().getProperty(KEY_SCRIPTS);
    }

    /** The class of the graphics hook the guest's screens are announced with. */
    int graphics() {
        return Integer.parseInt(read().getProperty(KEY_GRAPHICS));
    }

    private Properties read() {
        Properties properties = new Properties();
        if (!config.isFile()) {
            return properties;
        }
        try (InputStream in = new FileInputStream(config)) {
            properties.load(in);
        } catch (IOException e) {
            throw new IllegalStateException("cannot read " + config, e);
        }
        return properties;
    }

    private void write(Properties properties) throws IOException {
        File dir = config.getParentFile();
        if (!dir.isDirectory() && !dir.mkdirs()) {
            throw new IOException("cannot create " + dir);
        }
        try (OutputStream out = new FileOutputStream(config)) {
            properties.store(out, null);
        }
    }
}

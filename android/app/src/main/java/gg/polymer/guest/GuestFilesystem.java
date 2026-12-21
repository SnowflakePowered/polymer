package gg.polymer.guest;

import android.util.Log;

import java.util.Arrays;

final class GuestFilesystem {
    private static final String[] INTERNAL = {"/data/user/0/gg.polymer", "/data/data/gg.polymer"};
    private static final String[] EXTERNAL = {"/storage/emulated/0/Android/data/gg.polymer", "/sdcard/Android/data/gg.polymer", "/storage/self/primary/Android/data/gg.polymer"};
    private static final String[] EXCLUDED = {"/vfs", "/files/plugins", "/files/guests/guest0.properties", "/code_cache", "/lib"};
    private static final String[] LIBRARIES = {"/libjavacore.so", "/libopenjdk.so", "/libsqlite.so"};

    private GuestFilesystem() {
    }

    /** Routes the guest's identity directories into the VFS at {@code endpoint}, as {@code /android/data} and {@code /android/external}. */
    static void install(String library, String endpoint, String socket, String pluginLibraries) {
        System.load(library);
        String[] from = new String[INTERNAL.length + EXTERNAL.length];
        String[] to = new String[from.length];
        for (int i = 0; i < INTERNAL.length; i++) {
            from[i] = INTERNAL[i];
            to[i] = endpoint + "/android/data";
        }
        for (int i = 0; i < EXTERNAL.length; i++) {
            from[INTERNAL.length + i] = EXTERNAL[i];
            to[INTERNAL.length + i] = endpoint + "/android/external";
        }
        String[] libraries = Arrays.copyOf(LIBRARIES, LIBRARIES.length + 1);
        libraries[LIBRARIES.length] = pluginLibraries;
        configure(from, to, EXCLUDED, endpoint, socket, libraries);
        Thread reporter = new Thread(() -> {
            while (true) {
                long[] counts = counters();
                Log.i("polymer", "vfs rewritten " + counts[0] + " remote " + counts[1] + " excluded " + counts[2]);
                try {
                    Thread.sleep(5000);
                } catch (InterruptedException e) {
                    return;
                }
            }
        }, "polymer-vfs-report");
        reporter.setDaemon(true);
        reporter.start();
    }

    private static native void configure(String[] from, String[] to, String[] excluded, String endpoint, String socket, String[] libraries);

    static native long[] counters();
}

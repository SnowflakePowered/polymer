package gg.polymer.guest;

/** Runs the plugin's hook scripts in the guest, which reach the emulator's Java code through its class loader. */
final class GuestScripts {
    private GuestScripts() {
    }

    static native void start(String session, String directory, ClassLoader loader);
}

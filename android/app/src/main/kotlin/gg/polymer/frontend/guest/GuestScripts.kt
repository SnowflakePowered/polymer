package gg.polymer.frontend.guest

/** Runs the plugin's hook scripts in the guest, which reach the emulator's Java code through its class loader. */
internal object GuestScripts {
    @JvmStatic
    external fun start(session: String, directory: String, loader: ClassLoader)
}

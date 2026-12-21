package gg.polymer.guest;

import android.view.Surface;

final class GuestSurface {
    private GuestSurface() {
    }

    static void install(String library, Surface surface, String libraries, String session, int graphics) {
        System.load(library);
        substitute(surface, libraries, session, graphics);
    }

    private static native void substitute(Surface surface, String libraries, String session, int graphics);
}

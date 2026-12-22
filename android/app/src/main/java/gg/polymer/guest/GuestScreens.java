package gg.polymer.guest;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.ColorSpace;
import android.graphics.Rect;
import android.hardware.HardwareBuffer;
import android.view.Surface;
import android.view.WindowManager;

import java.nio.ByteBuffer;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/** Each session's screens: the windows of the main process's image readers, kept until the guest asks for them. */
public final class GuestScreens {
    private static final Map<String, Surface> SCREENS = new ConcurrentHashMap<>();

    private GuestScreens() {
    }

    private static String key(String session, int index) {
        return session + "/" + index;
    }

    static int[] size(Context context) {
        Rect bounds = context.getSystemService(WindowManager.class).getMaximumWindowMetrics().getBounds();
        return new int[]{bounds.width(), bounds.height()};
    }

    static void publish(String session, int index, Surface surface) {
        SCREENS.put(key(session, index), surface);
    }

    static void withdraw(String session, int index) {
        Surface surface = SCREENS.remove(key(session, index));
        if (surface != null) {
            surface.release();
        }
    }

    public static Surface screen(String session, int index) {
        return SCREENS.get(key(session, index));
    }

    /** The buffer's pixels as RGBA rows, read back through the GPU, or null when its format is no bitmap's. */
    public static byte[] snapshot(HardwareBuffer buffer) {
        Bitmap shown = Bitmap.wrapHardwareBuffer(buffer, ColorSpace.get(ColorSpace.Named.SRGB));
        buffer.close();
        if (shown == null) {
            return null;
        }
        Bitmap copy = shown.copy(Bitmap.Config.ARGB_8888, false);
        shown.recycle();
        ByteBuffer pixels = ByteBuffer.allocate(copy.getByteCount());
        copy.copyPixelsToBuffer(pixels);
        copy.recycle();
        return pixels.array();
    }
}

package gg.polymer.guest;

import android.app.Activity;
import android.content.Context;
import android.os.Bundle;
import android.view.Surface;
import android.view.SurfaceView;
import android.view.View;
import android.view.ViewGroup;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.WeakHashMap;
import java.util.concurrent.CopyOnWriteArraySet;

import gg.polymer.OverlayProvider;

/**
 * Stands the session's screens in for the surfaces the guest renders to. A surface of a {@link SurfaceView} in one
 * of the guest's activities is screen 0; any other surface the guest renders to, such as a presentation on a display
 * it made, takes the next screen, while the launch has one.
 */
final class GuestSurface {
    private static final Set<Activity> ACTIVITIES = new CopyOnWriteArraySet<>();
    private static final Map<Surface, Integer> ASSIGNED = new WeakHashMap<>();
    private static final Map<Integer, Surface> SCREENS = new HashMap<>();
    private static Context context;
    private static String session;

    private GuestSurface() {
    }

    static void install(String library, Context context, String libraries, String session, int graphics) {
        GuestSurface.context = context;
        GuestSurface.session = session;
        System.load(library);
        substitute(libraries, session, graphics);
    }

    static void attach(Activity activity) {
        ACTIVITIES.add(activity);
    }

    static void detach(Activity activity) {
        ACTIVITIES.remove(activity);
    }

    /** The index of the screen that stands in for {@code surface}, or -1 when none does. */
    static synchronized int screen(Surface surface) {
        for (Activity activity : ACTIVITIES) {
            if (contains(activity.getWindow().getDecorView(), surface)) {
                return window(0) == null ? -1 : 0;
            }
        }
        Integer assigned = ASSIGNED.get(surface);
        if (assigned != null) {
            return assigned;
        }
        List<Integer> taken = new ArrayList<>(ASSIGNED.values());
        int index = 1;
        while (taken.contains(index)) {
            index++;
        }
        if (window(index) == null) {
            return -1;
        }
        ASSIGNED.put(surface, index);
        return index;
    }

    /** The window of the session's screen {@code index}, or null when the launch has no such screen. */
    static synchronized Surface window(int index) {
        if (!SCREENS.containsKey(index)) {
            Bundle request = new Bundle();
            request.putInt(OverlayProvider.KEY_INDEX, index);
            Bundle reply = context.getContentResolver().call(OverlayProvider.AUTHORITY, OverlayProvider.METHOD_SURFACE, session, request);
            SCREENS.put(index, reply == null ? null : reply.getParcelable(OverlayProvider.KEY_SURFACE));
        }
        return SCREENS.get(index);
    }

    private static boolean contains(View view, Surface surface) {
        if (view instanceof SurfaceView && ((SurfaceView) view).getHolder().getSurface() == surface) {
            return true;
        }
        if (view instanceof ViewGroup) {
            ViewGroup group = (ViewGroup) view;
            for (int i = 0; i < group.getChildCount(); i++) {
                if (contains(group.getChildAt(i), surface)) {
                    return true;
                }
            }
        }
        return false;
    }

    private static native void substitute(String libraries, String session, int graphics);
}

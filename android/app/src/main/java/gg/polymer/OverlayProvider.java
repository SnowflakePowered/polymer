package gg.polymer;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.hardware.display.DisplayManager;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.view.Display;
import android.view.Surface;
import android.view.SurfaceControlViewHost;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.widget.FrameLayout;

import java.util.Objects;
import java.util.concurrent.CompletableFuture;

import gg.polymer.guest.GuestScreens;

public final class OverlayProvider extends ContentProvider {
    public static final String AUTHORITY = "gg.polymer.overlay";
    public static final String METHOD_ATTACH = "attach";
    public static final String METHOD_SURFACE = "surface";
    public static final String KEY_SURFACE = "surface";
    public static final String KEY_HOST_TOKEN = "hostToken";
    public static final String KEY_PACKAGE = "package";
    public static final String KEY_WIDTH = "width";
    public static final String KEY_HEIGHT = "height";

    private static volatile Surface output;
    private SurfaceControlViewHost host;

    /** The embedded session window's surface, or null while it does not exist. */
    public static Surface output() {
        return output;
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public Bundle call(String method, String arg, Bundle extras) {
        if (METHOD_SURFACE.equals(method)) {
            Bundle reply = new Bundle();
            reply.putParcelable(KEY_SURFACE, GuestScreens.screen(arg, 0));
            return reply;
        }
        IBinder token = extras.getBinder(KEY_HOST_TOKEN);
        int width = extras.getInt(KEY_WIDTH);
        int height = extras.getInt(KEY_HEIGHT);
        CompletableFuture<SurfaceControlViewHost.SurfacePackage> result = new CompletableFuture<>();
        new Handler(Looper.getMainLooper()).post(() -> {
            if (host != null) {
                host.release();
            }
            Display display = Objects.requireNonNull(getContext().getSystemService(DisplayManager.class)).getDisplay(Display.DEFAULT_DISPLAY);
            host = new SurfaceControlViewHost(getContext(), display, token);
            host.setView(overlay(), width, height);
            result.complete(host.getSurfacePackage());
        });
        Bundle reply = new Bundle();
        reply.putParcelable(KEY_PACKAGE, result.join());
        return reply;
    }

    private FrameLayout overlay() {
        FrameLayout root = new FrameLayout(getContext()) {
            @Override
            public boolean dispatchKeyEvent(android.view.KeyEvent event) {
                gg.polymer.input.Gamepads.dispatch(event);
                return true;
            }

            @Override
            public boolean dispatchGenericMotionEvent(android.view.MotionEvent event) {
                gg.polymer.input.Gamepads.dispatch(event);
                return true;
            }
        };
        root.setFocusable(true);
        root.setFocusableInTouchMode(true);
        SurfaceView screen = new SurfaceView(getContext());
        screen.getHolder().addCallback(new SurfaceHolder.Callback() {
            @Override
            public void surfaceCreated(SurfaceHolder holder) {
                output = holder.getSurface();
            }

            @Override
            public void surfaceChanged(SurfaceHolder holder, int format, int w, int h) {
            }

            @Override
            public void surfaceDestroyed(SurfaceHolder holder) {
                output = null;
            }
        });
        root.addView(screen, new FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT));
        return root;
    }

    @Override
    public Cursor query(Uri uri, String[] projection, String selection, String[] selectionArgs, String sortOrder) {
        return null;
    }

    @Override
    public String getType(Uri uri) {
        return null;
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        return null;
    }

    @Override
    public int delete(Uri uri, String selection, String[] selectionArgs) {
        return 0;
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] selectionArgs) {
        return 0;
    }
}

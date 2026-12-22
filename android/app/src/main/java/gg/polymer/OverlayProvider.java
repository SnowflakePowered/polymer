package gg.polymer;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.graphics.PixelFormat;
import android.hardware.display.DisplayManager;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.RemoteException;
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
    public static final String METHOD_RESIZE = "resize";
    public static final String KEY_SURFACE = "surface";
    public static final String KEY_HOST_TOKEN = "hostToken";
    public static final String KEY_GUEST = "guest";
    public static final String KEY_PACKAGE = "package";
    public static final String KEY_WIDTH = "width";
    public static final String KEY_HEIGHT = "height";
    public static final String KEY_INDEX = "index";

    private SurfaceControlViewHost host;
    private IBinder guest;

    /** Hands the shell the embedded session window's surface, or null once it is gone. */
    private static native void outputChanged(Surface surface);

    /** Hands the shell a touch on the session window: pressed is 1 as the finger lands, 0 as it lifts, -1 while it moves. */
    private static native void touched(float x, float y, int pressed);

    /** Gives the shell the session window's new size. */
    private static native void resized(int width, int height);

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public Bundle call(String method, String arg, Bundle extras) {
        if (METHOD_SURFACE.equals(method)) {
            Bundle reply = new Bundle();
            reply.putParcelable(KEY_SURFACE, GuestScreens.screen(arg, extras == null ? 0 : extras.getInt(KEY_INDEX)));
            return reply;
        }
        IBinder session = extras.getBinder(KEY_GUEST);
        int width = extras.getInt(KEY_WIDTH);
        int height = extras.getInt(KEY_HEIGHT);
        Handler main = new Handler(Looper.getMainLooper());
        if (METHOD_RESIZE.equals(method)) {
            main.post(() -> {
                if (host != null && guest == session) {
                    host.relayout(width, height);
                }
            });
            return null;
        }
        IBinder token = extras.getBinder(KEY_HOST_TOKEN);
        CompletableFuture<SurfaceControlViewHost.SurfacePackage> result = new CompletableFuture<>();
        main.post(() -> {
            if (host != null) {
                host.release();
            }
            Display display = Objects.requireNonNull(getContext().getSystemService(DisplayManager.class)).getDisplay(Display.DEFAULT_DISPLAY);
            SurfaceControlViewHost created = new SurfaceControlViewHost(getContext(), display, token);
            host = created;
            guest = session;
            FrameLayout root = overlay();
            created.setView(root, width, height);
            try {
                session.linkToDeath(() -> main.post(() -> {
                    created.release();
                    if (host == created) {
                        host = null;
                        guest = null;
                    }
                }), 0);
            } catch (RemoteException e) {
                created.release();
                host = null;
                guest = null;
            }
            root.getViewTreeObserver().registerFrameCommitCallback(() -> result.complete(created.getSurfacePackage()));
        });
        Bundle reply = new Bundle();
        reply.putParcelable(KEY_PACKAGE, result.join());
        return reply;
    }

    private FrameLayout overlay() {
        FrameLayout root = new FrameLayout(gg.polymer.shell.ShellActivity.current()) {
            @Override
            public boolean dispatchKeyEvent(android.view.KeyEvent event) {
                return gg.polymer.input.Gamepads.dispatch(event) || super.dispatchKeyEvent(event);
            }

            @Override
            public boolean onCheckIsTextEditor() {
                return true;
            }

            @Override
            public android.view.inputmethod.InputConnection onCreateInputConnection(android.view.inputmethod.EditorInfo info) {
                return gg.polymer.shell.ShellActivity.keyboard(info);
            }

            @Override
            public boolean dispatchGenericMotionEvent(android.view.MotionEvent event) {
                gg.polymer.input.Gamepads.dispatch(event);
                return true;
            }

            @Override
            public boolean dispatchTouchEvent(android.view.MotionEvent event) {
                int action = event.getActionMasked();
                int pressed = action == android.view.MotionEvent.ACTION_DOWN ? 1
                        : action == android.view.MotionEvent.ACTION_UP || action == android.view.MotionEvent.ACTION_CANCEL ? 0 : -1;
                touched(event.getX(), event.getY(), pressed);
                return true;
            }
        };
        root.setFocusable(true);
        root.setFocusableInTouchMode(true);
        SurfaceView screen = new SurfaceView(getContext());
        screen.getHolder().setFormat(PixelFormat.TRANSLUCENT);
        screen.getHolder().addCallback(new SurfaceHolder.Callback() {
            @Override
            public void surfaceCreated(SurfaceHolder holder) {
                outputChanged(holder.getSurface());
                gg.polymer.shell.ShellActivity.typeIn(root);
            }

            @Override
            public void surfaceChanged(SurfaceHolder holder, int format, int w, int h) {
                resized(w, h);
            }

            @Override
            public void surfaceDestroyed(SurfaceHolder holder) {
                gg.polymer.shell.ShellActivity.typeIn(null);
                outputChanged(null);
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

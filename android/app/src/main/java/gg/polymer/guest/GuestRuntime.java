package gg.polymer.guest;

import android.app.Activity;
import android.app.Application;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.content.res.loader.ResourcesLoader;
import android.content.res.loader.ResourcesProvider;
import android.graphics.PixelFormat;
import android.os.Binder;
import android.os.Bundle;
import android.os.IBinder;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.os.ParcelFileDescriptor;
import android.system.ErrnoException;
import android.system.Os;

import java.io.File;
import java.util.ArrayList;
import java.util.List;
import java.io.IOException;
import java.io.UncheckedIOException;

import dalvik.system.PathClassLoader;
import gg.polymer.OverlayProvider;
import gg.polymer.plugin.PluginManifest;
import gg.polymer.plugin.PluginPackage;

final class GuestRuntime implements Application.ActivityLifecycleCallbacks {
    private final GuestSlot slot;
    private final PluginPackage plugin;
    private final String applicationClass;
    private final ResourcesLoader resources = new ResourcesLoader();
    private PluginManifest manifest;
    private File dataDir;
    private File cacheDir;
    private boolean substituted;
    private String library;

    private GuestRuntime(GuestSlot slot, PluginPackage plugin, String applicationClass) {
        this.slot = slot;
        this.plugin = plugin;
        this.applicationClass = applicationClass;
        List<File> apks = new ArrayList<>(List.of(plugin.apk()));
        if (plugin.splits() != null) {
            for (String split : plugin.splits()) {
                apks.add(new File(split));
            }
        }
        for (File file : apks) {
            try (ParcelFileDescriptor apk = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)) {
                resources.addProvider(ResourcesProvider.loadFromApk(apk));
            } catch (IOException e) {
                throw new UncheckedIOException(e);
            }
        }
    }

    static GuestRuntime load(GuestSlot slot) {
        return new GuestRuntime(slot, slot.plugin(), slot.applicationClass());
    }

    /** The guest's loader: Polymer's own classes come from the host, and every library the guest bundles from its APK. */
    ClassLoader classLoader(ClassLoader host) {
        ClassLoader runtime = new ClassLoader(host.getParent()) {
            @Override
            protected Class<?> findClass(String name) throws ClassNotFoundException {
                if (name.startsWith("gg.polymer.")) {
                    return host.loadClass(name);
                }
                throw new ClassNotFoundException(name);
            }
        };
        return new PathClassLoader(plugin.classPath(), plugin.libraryPath(), runtime);
    }

    String applicationClass() {
        return applicationClass;
    }

    void attach(Application application) {
        application.registerActivityLifecycleCallbacks(this);
        GuestInstrumentation.install(this);
    }

    Intent route(Context context, Intent intent) {
        ComponentName component = intent.getComponent();
        if (component == null) {
            return intent;
        }
        PluginManifest declared = manifest(context);
        String owner = component.getPackageName();
        if (!owner.equals(context.getPackageName()) && !owner.equals(declared.packageName())) {
            return intent;
        }
        ActivityInfo target = declared.activity(component.getClassName());
        return target == null ? intent : slot.route(context, new Intent(intent), target);
    }

    private synchronized PluginManifest manifest(Context context) {
        if (manifest == null) {
            try {
                manifest = plugin.manifest(context.getPackageManager());
            } catch (IOException e) {
                throw new UncheckedIOException(e);
            }
        }
        return manifest;
    }

    @Override
    public void onActivityPreCreated(Activity activity, Bundle savedInstanceState) {
        GuestStorageContext.install(activity, dataDir, cacheDir);
        activity.getResources().addLoaders(resources);
        if (savedInstanceState == null) {
            GuestDocuments.grant(activity, activity.getIntent());
        }
        int theme = activity.getIntent().getIntExtra(GuestSlot.EXTRA_THEME, 0);
        if (theme != 0) {
            activity.setTheme(theme);
        }
    }

    void adoptIdentity(Application application) {
        String packageName = manifest(application).packageName();
        if (packageName == null || !packageName.matches("[A-Za-z][A-Za-z0-9_]*(\\.[A-Za-z][A-Za-z0-9_]*)*")) {
            throw new IllegalStateException("invalid guest package name: " + packageName);
        }
        try {
            Os.setenv("POLYMER_IPC_DIRECTORY", slot.ipc(), true);
            library = application.getPackageManager().getApplicationInfo(GuestSlot.HOST_PACKAGE, 0).nativeLibraryDir + "/libpolymer_guest.so";
            GuestFilesystem.install(library, slot.endpoint(), slot.socket(), plugin.directory());
        } catch (PackageManager.NameNotFoundException | ErrnoException e) {
            throw new IllegalStateException(e);
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
        if (slot.scripts() != null) {
            GuestScripts.start(slot.session(), slot.scripts(), application.getClassLoader());
        }
        dataDir = new File(application.getDataDir(), "guests/" + packageName);
        cacheDir = new File(application.getCacheDir(), "guests/" + packageName);
        GuestStorageContext.install(application, dataDir, cacheDir);
        ApplicationInfo info = application.getApplicationInfo();
        info.dataDir = application.getDataDir().getPath();
        info.sourceDir = plugin.apk().getPath();
        info.publicSourceDir = info.sourceDir;
        info.splitSourceDirs = plugin.splits();
        info.splitPublicSourceDirs = info.splitSourceDirs;
        info.nativeLibraryDir = plugin.nativeLibraryDir();
        application.getResources().addLoaders(resources);
    }

    @Override
    public void onActivityCreated(Activity activity, Bundle savedInstanceState) {
    }

    @Override
    public void onActivityPostCreated(Activity activity, Bundle savedInstanceState) {
        if (!substituted) {
            substituted = true;
            Bundle surface = activity.getContentResolver().call(OverlayProvider.AUTHORITY, OverlayProvider.METHOD_SURFACE, slot.session(), null);
            try {
                GuestSurface.install(library, surface.getParcelable(OverlayProvider.KEY_SURFACE),
                        new File(plugin.libraryPath().split(":")[0]).getCanonicalPath(), slot.session(), slot.graphics());
            } catch (IOException e) {
                throw new UncheckedIOException(e);
            }
        }
        SurfaceView view = new SurfaceView(activity);
        view.setZOrderOnTop(true);
        view.getHolder().setFormat(PixelFormat.TRANSLUCENT);
        view.getHolder().addCallback(new SurfaceHolder.Callback() {
            @Override
            public void surfaceCreated(SurfaceHolder holder) {
                Bundle request = new Bundle();
                request.putBinder(OverlayProvider.KEY_HOST_TOKEN, view.getHostToken());
                request.putBinder(OverlayProvider.KEY_GUEST, session);
                request.putInt(OverlayProvider.KEY_WIDTH, view.getWidth());
                request.putInt(OverlayProvider.KEY_HEIGHT, view.getHeight());
                Bundle reply = activity.getContentResolver().call(OverlayProvider.AUTHORITY, OverlayProvider.METHOD_ATTACH, null, request);
                view.setChildSurfacePackage(reply.getParcelable(OverlayProvider.KEY_PACKAGE));
                view.setFocusable(true);
                view.setOnApplyWindowInsetsListener((v, insets) -> {
                    resize(activity, session, v.getWidth(), v.getHeight() - insets.getInsets(WindowInsets.Type.ime()).bottom);
                    return insets;
                });
                view.setFocusableInTouchMode(true);
                view.getViewTreeObserver().addOnWindowFocusChangeListener(focused -> {
                    if (focused) {
                        view.clearFocus();
                        view.requestFocus();
                    }
                });
                view.getViewTreeObserver().addOnGlobalFocusChangeListener((previous, current) -> {
                    if (current != view && view.hasWindowFocus()) {
                        view.post(view::requestFocus);
                    }
                });
                view.getViewTreeObserver().registerFrameCommitCallback(() -> {
                    if (view.hasWindowFocus()) {
                        view.clearFocus();
                        view.requestFocus();
                    }
                });
                view.invalidate();
            }

            @Override
            public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
                resize(activity, session, width, height - view.getRootWindowInsets().getInsets(WindowInsets.Type.ime()).bottom);
            }

            @Override
            public void surfaceDestroyed(SurfaceHolder holder) {
            }
        });
        activity.addContentView(view, new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
    }

    /** Sizes the overlay of {@code session} to the part of its window the system keyboard leaves free. */
    private static void resize(Activity activity, IBinder session, int width, int height) {
        Bundle request = new Bundle();
        request.putBinder(OverlayProvider.KEY_GUEST, session);
        request.putInt(OverlayProvider.KEY_WIDTH, width);
        request.putInt(OverlayProvider.KEY_HEIGHT, height);
        activity.getContentResolver().call(OverlayProvider.AUTHORITY, OverlayProvider.METHOD_RESIZE, null, request);
    }

    @Override
    public void onActivityStarted(Activity activity) {
    }

    @Override
    public void onActivityResumed(Activity activity) {
    }

    @Override
    public void onActivityPaused(Activity activity) {
    }

    @Override
    public void onActivityStopped(Activity activity) {
    }

    @Override
    public void onActivitySaveInstanceState(Activity activity, Bundle outState) {
    }

    @Override
    public void onActivityDestroyed(Activity activity) {
    }
}

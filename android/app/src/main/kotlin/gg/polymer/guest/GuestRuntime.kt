package gg.polymer.guest

import android.app.Activity
import android.app.Application
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.loader.ResourcesLoader
import android.content.res.loader.ResourcesProvider
import android.graphics.PixelFormat
import android.os.Binder
import android.os.Bundle
import android.os.IBinder
import android.os.ParcelFileDescriptor
import android.system.ErrnoException
import android.system.Os
import android.view.SurfaceControlViewHost
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.ViewGroup
import android.view.WindowInsets
import androidx.core.os.BundleCompat
import dalvik.system.PathClassLoader
import gg.polymer.OverlayProvider
import gg.polymer.plugin.PluginManifest
import java.io.File

internal class GuestRuntime(private val slot: GuestSlot) : Application.ActivityLifecycleCallbacks {
    private val assignment = slot.assignment
    private val plugin = assignment.plugin
    val applicationClass = assignment.applicationClass
    private val resources = ResourcesLoader()
    private var manifest: PluginManifest? = null
    private lateinit var dataDir: File
    private lateinit var cacheDir: File
    private var substituted = false

    init {
        for (file in listOf(plugin.apk) + plugin.splits.orEmpty().map(::File)) {
            ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY).use {
                resources.addProvider(ResourcesProvider.loadFromApk(it))
            }
        }
    }

    /** The guest's loader: Polymer's own classes come from the host, and every library the guest bundles from its APK. */
    fun classLoader(host: ClassLoader): ClassLoader {
        val polymer = object : ClassLoader(host.parent) {
            override fun findClass(name: String): Class<*> =
                if (name.startsWith("gg.polymer.")) host.loadClass(name) else throw ClassNotFoundException(name)
        }
        return PathClassLoader(plugin.classPath, plugin.libraryPath, polymer)
    }

    fun attach(application: Application) {
        application.registerActivityLifecycleCallbacks(this)
        GuestInstrumentation.install(this)
    }

    fun route(context: Context, intent: Intent): Intent {
        val component = intent.component ?: return intent
        val declared = manifest(context)
        val owner = component.packageName
        if (owner != context.packageName && owner != declared.packageName) {
            return intent
        }
        val target = declared.activity(component.className) ?: return intent
        return slot.route(context, Intent(intent), target)
    }

    @Synchronized
    private fun manifest(context: Context): PluginManifest =
        manifest ?: plugin.manifest(context.packageManager).also { manifest = it }

    override fun onActivityPreCreated(activity: Activity, savedInstanceState: Bundle?) {
        GuestStorageContext.install(activity, dataDir, cacheDir)
        activity.resources.addLoaders(resources)
        if (savedInstanceState == null) {
            GuestDocuments.grant(activity, activity.intent)
        }
        activity.intent.getIntExtra(GuestSlot.EXTRA_THEME, 0).takeIf { it != 0 }?.let(activity::setTheme)
    }

    fun adoptIdentity(application: Application) {
        val packageName = manifest(application).packageName
        check(packageName != null && packageName.matches(PACKAGE_NAME)) { "invalid guest package name: $packageName" }
        val library = try {
            Os.setenv("POLYMER_IPC_DIRECTORY", assignment.ipc, true)
            application.packageManager.getApplicationInfo(GuestSlot.HOST_PACKAGE, 0).nativeLibraryDir + "/libpolymer_guest.so"
        } catch (e: PackageManager.NameNotFoundException) {
            throw IllegalStateException(e)
        } catch (e: ErrnoException) {
            throw IllegalStateException(e)
        }
        GuestFilesystem.install(library, assignment.endpoint, assignment.socket, plugin.directory)
        hello(assignment.hello)
        assignment.scripts?.let { GuestScripts.start(assignment.session, it, application.classLoader) }
        dataDir = File(application.dataDir, "guests/$packageName")
        cacheDir = File(application.cacheDir, "guests/$packageName")
        GuestStorageContext.install(application, dataDir, cacheDir)
        val info = application.applicationInfo
        info.dataDir = application.dataDir.path
        info.sourceDir = plugin.apk.path
        info.publicSourceDir = info.sourceDir
        info.splitSourceDirs = plugin.splits
        info.splitPublicSourceDirs = info.splitSourceDirs
        info.nativeLibraryDir = plugin.nativeLibraryDir
        application.resources.addLoaders(resources)
    }

    override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) {
    }

    override fun onActivityPostCreated(activity: Activity, savedInstanceState: Bundle?) {
        GuestSurface.attach(activity)
        if (!substituted) {
            substituted = true
            GuestSurface.install(activity.applicationContext, plugin.directory, assignment.session, assignment.graphics)
        }
        val view = SurfaceView(activity)
        val session = Binder()
        view.setZOrderOnTop(true)
        view.holder.setFormat(PixelFormat.TRANSLUCENT)
        view.isFocusable = true
        view.isFocusableInTouchMode = true
        view.setOnApplyWindowInsetsListener { v, insets ->
            resize(activity, session, v.width, v.height - insets.getInsets(WindowInsets.Type.ime()).bottom)
            insets
        }
        view.viewTreeObserver.addOnWindowFocusChangeListener { focused ->
            if (focused) {
                view.clearFocus()
                view.requestFocus()
            }
        }
        view.viewTreeObserver.addOnGlobalFocusChangeListener { _, current ->
            if (current !== view && view.hasWindowFocus()) {
                view.post { view.requestFocus() }
            }
        }
        view.holder.addCallback(object : SurfaceHolder.Callback {
            @Suppress("DEPRECATION")
            override fun surfaceCreated(holder: SurfaceHolder) {
                val request = Bundle().apply {
                    putBinder(OverlayProvider.KEY_HOST_TOKEN, view.hostToken)
                    putBinder(OverlayProvider.KEY_GUEST, session)
                    putInt(OverlayProvider.KEY_WIDTH, view.width)
                    putInt(OverlayProvider.KEY_HEIGHT, view.height)
                }
                val reply = activity.contentResolver.call(OverlayProvider.AUTHORITY, OverlayProvider.METHOD_ATTACH, null, request)
                val overlay = reply?.let { BundleCompat.getParcelable(it, OverlayProvider.KEY_PACKAGE, SurfaceControlViewHost.SurfacePackage::class.java) }
                view.setChildSurfacePackage(checkNotNull(overlay) { "the shell gave the session window no overlay" })
                view.viewTreeObserver.registerFrameCommitCallback {
                    if (view.hasWindowFocus()) {
                        view.clearFocus()
                        view.requestFocus()
                    }
                }
                view.invalidate()
            }

            override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
                resize(activity, session, width, height - (view.rootWindowInsets?.getInsets(WindowInsets.Type.ime())?.bottom ?: 0))
            }

            override fun surfaceDestroyed(holder: SurfaceHolder) {
            }
        })
        activity.addContentView(view, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
    }

    override fun onActivityStarted(activity: Activity) {
    }

    override fun onActivityResumed(activity: Activity) {
    }

    override fun onActivityPaused(activity: Activity) {
    }

    override fun onActivityStopped(activity: Activity) {
    }

    override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) {
    }

    override fun onActivityDestroyed(activity: Activity) {
        GuestSurface.detach(activity)
    }

    companion object {
        private val PACKAGE_NAME = Regex("[A-Za-z][A-Za-z0-9_]*(\\.[A-Za-z][A-Za-z0-9_]*)*")

        /** Connects to the launcher's [socket], which tells it this process's PID. */
        @JvmStatic
        private external fun hello(socket: String)

        /** Sizes the overlay of [session] to the part of its window the system keyboard leaves free. */
        private fun resize(activity: Activity, session: IBinder, width: Int, height: Int) {
            val request = Bundle().apply {
                putBinder(OverlayProvider.KEY_GUEST, session)
                putInt(OverlayProvider.KEY_WIDTH, width)
                putInt(OverlayProvider.KEY_HEIGHT, height)
            }
            activity.contentResolver.call(OverlayProvider.AUTHORITY, OverlayProvider.METHOD_RESIZE, null, request)
        }
    }
}

package gg.polymer.frontend.guest

import android.app.Activity
import android.app.NativeActivity
import android.content.ContentProviderClient
import android.content.Context
import android.os.Bundle
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import androidx.core.os.BundleCompat
import gg.polymer.frontend.OverlayProvider
import java.util.WeakHashMap
import java.util.concurrent.ConcurrentHashMap

/**
 * Stands the session's screens in for the surfaces the guest renders to. A surface of a [SurfaceView] in one
 * of the guest's activities, or the window of a [NativeActivity], is screen 0; any other surface the guest renders to, such as a presentation on a display
 * it made, takes the next screen, while the launch has one.
 */
internal object GuestSurface {
    /** The surfaces of the [SurfaceView]s in each of the guest's activities, as their last layout left them. */
    private val ACTIVITIES = ConcurrentHashMap<Activity, List<Surface>>()
    /** The window surface each of the guest's native activities took. */
    private val WINDOWS = ConcurrentHashMap<Activity, Surface>()
    private val ASSIGNED = WeakHashMap<Surface, Int>()
    private val SCREENS = HashMap<Int, Surface>()
    private lateinit var provider: ContentProviderClient
    private lateinit var session: String

    /** Stands the session's screens in for the guest's surfaces. `libpolymer_guest.so` is loaded by [GuestFilesystem.install] already. */
    @Synchronized
    fun install(context: Context, libraries: String, session: String, graphics: Int) {
        provider = checkNotNull(context.contentResolver.acquireContentProviderClient(OverlayProvider.AUTHORITY))
        this.session = session
        substitute(libraries, session, graphics)
    }

    /** Follows [activity]'s views on its UI thread, where they may be read, for the surfaces [screen] is asked about. */
    fun attach(activity: Activity) {
        val root = activity.window.decorView
        ACTIVITIES[activity] = root.surfaces()
        root.viewTreeObserver.addOnGlobalLayoutListener {
            if (ACTIVITIES.containsKey(activity)) {
                ACTIVITIES[activity] = root.surfaces()
            }
        }
        if (activity is NativeActivity) {
            activity.window.takeSurface(object : SurfaceHolder.Callback2 by activity {
                override fun surfaceCreated(holder: SurfaceHolder) {
                    WINDOWS[activity] = holder.surface
                    activity.surfaceCreated(holder)
                }
            })
        }
    }

    fun detach(activity: Activity) {
        ACTIVITIES -= activity
        WINDOWS -= activity
    }

    /** The index of the screen that stands in for [surface], or -1 when none does. */
    @JvmStatic
    @Synchronized
    fun screen(surface: Surface): Int {
        if ((ACTIVITIES.values.flatten() + WINDOWS.values).any { it === surface }) {
            return if (window(0) == null) -1 else 0
        }
        ASSIGNED[surface]?.let { return it }
        val taken = ASSIGNED.values.toSet()
        val index = generateSequence(1) { it + 1 }.first { it !in taken }
        if (window(index) == null) {
            return -1
        }
        ASSIGNED[surface] = index
        return index
    }

    /** The window of the session's screen [index], or null when the launch has no such screen yet. */
    @JvmStatic
    @Synchronized
    fun window(index: Int): Surface? = SCREENS[index] ?: run {
        val request = Bundle().apply { putInt(OverlayProvider.KEY_INDEX, index) }
        provider.call(OverlayProvider.METHOD_SURFACE, session, request)
            ?.let { BundleCompat.getParcelable(it, OverlayProvider.KEY_SURFACE, Surface::class.java) }
            ?.also { SCREENS[index] = it }
    }

    private fun View.surfaces(): List<Surface> = when (this) {
        is SurfaceView -> listOf(holder.surface)
        is ViewGroup -> (0 until childCount).flatMap { getChildAt(it).surfaces() }
        else -> emptyList()
    }

    @JvmStatic
    private external fun substitute(libraries: String, session: String, graphics: Int)
}

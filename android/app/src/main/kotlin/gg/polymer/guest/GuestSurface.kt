package gg.polymer.guest

import android.app.Activity
import android.content.Context
import android.os.Bundle
import android.view.Surface
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import androidx.core.os.BundleCompat
import gg.polymer.OverlayProvider
import java.util.WeakHashMap
import java.util.concurrent.CopyOnWriteArraySet

/**
 * Stands the session's screens in for the surfaces the guest renders to. A surface of a [SurfaceView] in one
 * of the guest's activities is screen 0; any other surface the guest renders to, such as a presentation on a display
 * it made, takes the next screen, while the launch has one.
 */
internal object GuestSurface {
    private val ACTIVITIES = CopyOnWriteArraySet<Activity>()
    private val ASSIGNED = WeakHashMap<Surface, Int>()
    private val SCREENS = HashMap<Int, Surface>()
    private lateinit var context: Context
    private lateinit var session: String

    /** Stands the session's screens in for the guest's surfaces. `libpolymer_guest.so` is loaded by [GuestFilesystem.install] already. */
    @Synchronized
    fun install(context: Context, libraries: String, session: String, graphics: Int) {
        this.context = context
        this.session = session
        substitute(libraries, session, graphics)
    }

    fun attach(activity: Activity) {
        ACTIVITIES += activity
    }

    fun detach(activity: Activity) {
        ACTIVITIES -= activity
    }

    /** The index of the screen that stands in for [surface], or -1 when none does. */
    @JvmStatic
    @Synchronized
    fun screen(surface: Surface): Int {
        if (ACTIVITIES.any { it.window.decorView.shows(surface) }) {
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
        context.contentResolver
            .call(OverlayProvider.AUTHORITY, OverlayProvider.METHOD_SURFACE, session, request)
            ?.let { BundleCompat.getParcelable(it, OverlayProvider.KEY_SURFACE, Surface::class.java) }
            ?.also { SCREENS[index] = it }
    }

    private fun View.shows(surface: Surface): Boolean = when (this) {
        is SurfaceView -> holder.surface === surface
        is ViewGroup -> (0 until childCount).any { getChildAt(it).shows(surface) }
        else -> false
    }

    @JvmStatic
    private external fun substitute(libraries: String, session: String, graphics: Int)
}

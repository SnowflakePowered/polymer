package gg.polymer.frontend.guest

import android.app.Activity
import android.app.Application
import android.app.Instrumentation
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.os.Bundle
import android.os.IBinder
import android.view.Surface
import java.lang.reflect.Field
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Method

internal class GuestInstrumentation private constructor(
    private val base: Instrumentation,
    private val runtime: GuestRuntime,
) : Instrumentation() {
    private val startFromActivity = hiddenStart(Activity::class.java)
    private val startFromFragment = hiddenStart(String::class.java)
    @Volatile private var orientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
    @Volatile private var resumed: Activity? = null

    override fun callApplicationOnCreate(app: Application) {
        runtime.adoptIdentity(app)
        runtime.installStartupProviders(app)
        base.callApplicationOnCreate(app)
    }

    /** Polymer's UI shares the session window, so the window keeps Polymer's orientation whatever the emulator asks for. */
    override fun callActivityOnPostCreate(activity: Activity, savedInstanceState: Bundle?) {
        base.callActivityOnPostCreate(activity, savedInstanceState)
        activity.requestedOrientation = orientation
    }

    override fun callActivityOnResume(activity: Activity) {
        base.callActivityOnResume(activity)
        resumed = activity
        activity.requestedOrientation = orientation
    }

    override fun callActivityOnDestroy(activity: Activity) {
        if (resumed === activity) resumed = null
        base.callActivityOnDestroy(activity)
    }

    /** Keeps the screen the way up it is, for a game that is played by turning the device. Called by the hooks. */
    @Suppress("unused")
    fun lockRotation() {
        orientation = when (resumed?.display?.rotation) {
            Surface.ROTATION_180, Surface.ROTATION_270 -> ActivityInfo.SCREEN_ORIENTATION_REVERSE_LANDSCAPE
            else -> ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE
        }
        resumed?.requestedOrientation = orientation
    }

    override fun newActivity(cl: ClassLoader, className: String, intent: Intent?): Activity =
        base.newActivity(cl, className, intent)

    fun execStartActivity(
        who: Context,
        contextThread: IBinder?,
        token: IBinder?,
        target: Activity?,
        intent: Intent,
        requestCode: Int,
        options: Bundle?,
    ): ActivityResult? = forward(startFromActivity, who, contextThread, token, target, runtime.route(who, intent), requestCode, options)

    fun execStartActivity(
        who: Context,
        contextThread: IBinder?,
        token: IBinder?,
        target: String?,
        intent: Intent,
        requestCode: Int,
        options: Bundle?,
    ): ActivityResult? = forward(startFromFragment, who, contextThread, token, target, runtime.route(who, intent), requestCode, options)

    private fun forward(method: Method, vararg args: Any?): ActivityResult? = try {
        method.invoke(base, *args) as ActivityResult?
    } catch (e: InvocationTargetException) {
        throw e.cause as? RuntimeException ?: IllegalStateException(e.cause)
    }

    companion object {
        /** The hidden `execStartActivity` overload whose target is a [target]. */
        private fun hiddenStart(target: Class<*>): Method = Instrumentation::class.java.getMethod(
            "execStartActivity",
            Context::class.java,
            IBinder::class.java,
            IBinder::class.java,
            target,
            Intent::class.java,
            Int::class.java,
            Bundle::class.java,
        )

        /** The process's instrumentation, to be read before guest code can replace it. */
        fun current(): Instrumentation = activityThread { thread, field -> field.get(thread) as Instrumentation }

        fun install(base: Instrumentation, runtime: GuestRuntime) =
            activityThread { thread, field -> field.set(thread, GuestInstrumentation(base, runtime)) }

        private fun <T> activityThread(use: (Any?, Field) -> T): T =
            try {
                val threadClass = Class.forName("android.app.ActivityThread")
                val thread = threadClass.getMethod("currentActivityThread").invoke(null)
                use(thread, threadClass.getDeclaredField("mInstrumentation").apply { isAccessible = true })
            } catch (e: ReflectiveOperationException) {
                throw IllegalStateException("cannot install guest instrumentation", e)
            }
    }
}

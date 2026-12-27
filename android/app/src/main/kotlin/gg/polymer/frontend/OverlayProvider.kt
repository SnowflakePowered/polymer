package gg.polymer.frontend

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.RemoteException
import android.view.Display
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.Surface
import android.view.SurfaceControlViewHost
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.widget.FrameLayout
import gg.polymer.frontend.guest.GuestScreens
import gg.polymer.frontend.input.Gamepads
import gg.polymer.frontend.shell.ShellActivity
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ExecutionException
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException

class OverlayProvider : ContentProvider() {
    private var host: SurfaceControlViewHost? = null
    private var guest: IBinder? = null

    override fun onCreate() = true

    override fun call(method: String, arg: String?, extras: Bundle?): Bundle? {
        if (method == METHOD_SURFACE) {
            return Bundle().apply {
                putParcelable(KEY_SURFACE, arg?.let { GuestScreens.screen(it, extras?.getInt(KEY_INDEX) ?: 0) })
            }
        }
        val request = requireNotNull(extras)
        val session = request.getBinder(KEY_GUEST)
        val width = request.getInt(KEY_WIDTH)
        val height = request.getInt(KEY_HEIGHT)
        val main = Handler(Looper.getMainLooper())
        if (method == METHOD_RESIZE) {
            main.post { host?.takeIf { guest === session }?.relayout(width, height) }
            return null
        }
        val token = request.getBinder(KEY_HOST_TOKEN)
        val result = CompletableFuture<SurfaceControlViewHost.SurfacePackage?>()
        main.post {
            try {
                val activity = checkNotNull(ShellActivity.current()) { "the shell has no activity to show the overlay from" }
                host?.release()
                val display = activity.getSystemService(DisplayManager::class.java).getDisplay(Display.DEFAULT_DISPLAY)
                val created = SurfaceControlViewHost(activity, display, token)
                host = created
                guest = session
                val root = overlay(activity)
                created.setView(root, width, height)
                try {
                    requireNotNull(session).linkToDeath({ main.post { forget(created) } }, 0)
                } catch (_: RemoteException) {
                    forget(created)
                    result.complete(null)
                    return@post
                }
                root.viewTreeObserver.registerFrameCommitCallback { result.complete(created.surfacePackage) }
            } catch (e: RuntimeException) {
                result.completeExceptionally(e)
            }
        }
        val overlay = try {
            result.get(ATTACH_TIMEOUT_SECONDS, TimeUnit.SECONDS)
        } catch (e: ExecutionException) {
            throw IllegalStateException("the overlay failed to attach", e.cause)
        } catch (e: TimeoutException) {
            throw IllegalStateException("the overlay took too long to attach", e)
        }
        return Bundle().apply { putParcelable(KEY_PACKAGE, overlay) }
    }

    /** Releases [created], and stops showing the overlay when it is the current one. */
    private fun forget(created: SurfaceControlViewHost) {
        created.release()
        if (host === created) {
            host = null
            guest = null
        }
    }

    private fun overlay(activity: ShellActivity): FrameLayout {
        val root = object : FrameLayout(activity) {
            override fun dispatchKeyEvent(event: KeyEvent) = Gamepads.dispatch(event) || super.dispatchKeyEvent(event)

            override fun onCheckIsTextEditor() = true

            override fun onCreateInputConnection(info: EditorInfo): InputConnection? = ShellActivity.keyboard(info)

            override fun dispatchGenericMotionEvent(event: MotionEvent): Boolean {
                Gamepads.dispatch(event)
                return true
            }

            override fun dispatchTouchEvent(event: MotionEvent): Boolean {
                val action = event.actionMasked
                val all = action == MotionEvent.ACTION_MOVE || action == MotionEvent.ACTION_CANCEL
                val indices = if (all) 0 until event.pointerCount else event.actionIndex..event.actionIndex
                for (index in indices) {
                    touched(event.getPointerId(index), event.getX(index), event.getY(index), action)
                }
                return true
            }
        }
        root.isFocusable = true
        root.isFocusableInTouchMode = true
        val screen = SurfaceView(activity)
        screen.holder.setFormat(PixelFormat.TRANSLUCENT)
        screen.holder.addCallback(object : SurfaceHolder.Callback {
            override fun surfaceCreated(holder: SurfaceHolder) {
                outputChanged(holder.surface)
                ShellActivity.typeIn(root)
            }

            override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
                resized(width, height)
            }

            override fun surfaceDestroyed(holder: SurfaceHolder) {
                ShellActivity.typeIn(null)
                outputChanged(null)
            }
        })
        root.addView(screen, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
        return root
    }

    override fun query(uri: Uri, projection: Array<String>?, selection: String?, selectionArgs: Array<String>?, sortOrder: String?): Cursor? = null

    override fun getType(uri: Uri): String? = null

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null

    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<String>?) = 0

    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<String>?) = 0

    companion object {
        const val AUTHORITY = BuildConfig.APPLICATION_ID + ".overlay"
        const val METHOD_ATTACH = "attach"
        const val METHOD_SURFACE = "surface"
        const val METHOD_RESIZE = "resize"
        const val KEY_SURFACE = "surface"
        const val KEY_HOST_TOKEN = "hostToken"
        const val KEY_GUEST = "guest"
        const val KEY_PACKAGE = "package"
        const val KEY_WIDTH = "width"
        const val KEY_HEIGHT = "height"
        const val KEY_INDEX = "index"
        private const val ATTACH_TIMEOUT_SECONDS = 5L

        /** Hands the shell the embedded session window's surface, or null once it is gone. */
        @JvmStatic
        private external fun outputChanged(surface: Surface?)

        /** Hands the shell a touch on the session window: pressed is 1 as the finger lands, 0 as it lifts, -1 while it moves. */
        @JvmStatic
        private external fun touched(id: Int, x: Float, y: Float, action: Int)

        /** Gives the shell the session window's new size. */
        @JvmStatic
        private external fun resized(width: Int, height: Int)
    }
}

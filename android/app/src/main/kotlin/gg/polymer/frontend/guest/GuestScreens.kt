package gg.polymer.frontend.guest

import android.content.Context
import android.graphics.Bitmap
import android.graphics.ColorSpace
import android.graphics.Picture
import android.hardware.HardwareBuffer
import android.view.Surface
import android.view.WindowManager
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap

/** Each session's screens: the windows of the main process's image readers, kept until the guest asks for them. */
object GuestScreens {
    private val SCREENS = ConcurrentHashMap<String, Surface>()

    private fun key(session: String, index: Int) = "$session/$index"

    @JvmStatic
    fun size(context: Context): IntArray {
        val bounds = context.getSystemService(WindowManager::class.java).maximumWindowMetrics.bounds
        return intArrayOf(bounds.width(), bounds.height())
    }

    @JvmStatic
    fun publish(session: String, index: Int, surface: Surface) {
        SCREENS[key(session, index)] = surface
    }

    @JvmStatic
    fun withdraw(session: String, index: Int) {
        SCREENS.remove(key(session, index))?.release()
    }

    @JvmStatic
    fun screen(session: String, index: Int): Surface? = SCREENS[key(session, index)]

    /** The buffer's pixels as RGBA rows, read back through the GPU, or null when its format is no bitmap's. */
    @JvmStatic
    fun snapshot(buffer: HardwareBuffer): ByteArray? {
        val shown = buffer.use { Bitmap.wrapHardwareBuffer(it, ColorSpace.get(ColorSpace.Named.SRGB)) } ?: return null
        val copy = try {
            val picture = Picture()
            picture.beginRecording(shown.width, shown.height).drawBitmap(shown, 0f, 0f, null)
            picture.endRecording()
            Bitmap.createBitmap(picture, shown.width, shown.height, Bitmap.Config.ARGB_8888)
        } finally {
            shown.recycle()
        }
        try {
            val pixels = ByteBuffer.allocate(copy.byteCount)
            copy.copyPixelsToBuffer(pixels)
            return pixels.array()
        } finally {
            copy.recycle()
        }
    }
}

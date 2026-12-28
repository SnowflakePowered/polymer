package gg.polymer.frontend.system

import android.content.Context
import android.content.Intent
import android.database.ContentObserver
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.drawable.Drawable
import android.media.AudioManager
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.util.Base64
import java.io.ByteArrayOutputStream
import org.json.JSONObject

object Home {
    @Volatile private var started = false

    @JvmStatic private external fun changed(json: String)
    @JvmStatic private external fun levelChanged(volume: Boolean)

    private class LevelObserver(private val volume: Boolean) : ContentObserver(Handler(Looper.getMainLooper())) {
        private var clients = 0

        override fun onChange(selfChange: Boolean) = levelChanged(volume)

        @Synchronized fun watch(context: Context, enable: Boolean) {
            val resolver = context.contentResolver
            if (enable && clients == 0) {
                val uri = if (volume) Settings.System.CONTENT_URI else Settings.System.getUriFor(Settings.System.SCREEN_BRIGHTNESS)
                resolver.registerContentObserver(uri, volume, this)
            } else if (!enable && clients == 1) {
                resolver.unregisterContentObserver(this)
            }
            clients += if (enable) 1 else -1
        }
    }

    private val brightnessObserver = LevelObserver(false)
    private val volumeObserver = LevelObserver(true)

    fun emit(type: String, detail: JSONObject? = null) {
        if (started) changed(JSONObject().put("type", type).put("detail", detail).toString())
    }

    @JvmStatic fun call(context: Context, method: String, json: String): String {
        val app = context.applicationContext
        val args = JSONObject(json)
        val result = when (method) {
            "start" -> {
                Applications.start(app)
                started = true
            }
            "applications" -> Applications.list(app)
            "watch", "unwatch" -> {
                val observer = if (args.getBoolean("volume")) volumeObserver else brightnessObserver
                observer.watch(app, method == "watch")
            }
            "launchIntent" -> Applications.launch(app, args)
            else -> Notifications.call(app, method, args)
        }
        return if (result == Unit) "null" else result.toString()
    }

    @JvmStatic fun level(context: Context, volume: Boolean, value: Float): Float {
        if (volume) {
            val audio = checkNotNull(context.getSystemService(AudioManager::class.java))
            val stream = AudioManager.STREAM_MUSIC
            val max = audio.getStreamMaxVolume(stream)
            if (value >= 0) audio.setStreamVolume(stream, Math.round(max * value), 0)
            return audio.getStreamVolume(stream).toFloat() / max
        }
        val resolver = context.contentResolver
        val key = Settings.System.SCREEN_BRIGHTNESS
        if (value >= 0) {
            if (!Settings.System.canWrite(context)) {
                val uri = Uri.fromParts("package", context.packageName, null)
                context.startActivity(Intent(Settings.ACTION_MANAGE_WRITE_SETTINGS, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                error("Grant modify system settings access and retry")
            }
            check(Settings.System.putInt(resolver, key, Math.round(255 * value)))
        }
        return Settings.System.getInt(resolver, key).coerceIn(0, 255) / 255f
    }

    fun icon(drawable: Drawable): String {
        val bitmap = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888)
        drawable.setBounds(0, 0, bitmap.width, bitmap.height)
        drawable.draw(Canvas(bitmap))
        val bytes = ByteArrayOutputStream()
        bitmap.compress(Bitmap.CompressFormat.PNG, 100, bytes)
        return "data:image/png;base64," + Base64.encodeToString(bytes.toByteArray(), Base64.NO_WRAP)
    }
}

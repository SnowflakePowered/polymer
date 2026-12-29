package gg.polymer.frontend.shell

import android.content.ActivityNotFoundException
import android.content.Intent
import android.graphics.PixelFormat
import android.media.AudioAttributes
import android.net.Uri
import android.os.Bundle
import android.os.Environment
import android.os.VibrationEffect
import android.os.Vibrator
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.Settings
import android.text.InputType
import android.util.Log
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.google.androidgamesdk.GameActivity
import com.google.androidgamesdk.gametextinput.GameTextInput
import com.google.androidgamesdk.gametextinput.InputConnection
import com.google.androidgamesdk.gametextinput.State
import gg.polymer.frontend.guest.GuestSlot
import gg.polymer.frontend.input.Gamepads
import gg.polymer.frontend.system.Home
import com.google.androidgamesdk.gametextinput.Settings as TextInputSettings

/**
 * The shell's window, fullscreen. Gamepads go to Polymer's input hub instead of winit. The system keyboard
 * stays docked below the shell, so the theme's text field remains in view.
 */
open class ShellActivity : GameActivity() {
    private var pickIntent: Intent? = null
    private var keyboard: InputConnection? = null

    private val vibrator by lazy { getSystemService(Vibrator::class.java) }
    private val touchAttributes = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_ASSISTANCE_SONIFICATION)
        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
        .build()
    private var focused = false
    private var vibrating = false

    private val documents = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val data = result.data
        val clip = data?.clipData
        val uris = when {
            result.resultCode != RESULT_OK || data == null -> emptyList()
            clip != null -> List(clip.itemCount) { clip.getItemAt(it).uri }
            else -> listOfNotNull(data.data)
        }
        picked(uris.mapNotNull(::path).toTypedArray())
    }

    private val access = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        val intent = pickIntent
        if (intent != null && Environment.isExternalStorageManager()) {
            documents.launch(intent)
        } else {
            picked(emptyArray())
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        created = this
        mSurfaceView.holder.setFormat(PixelFormat.TRANSLUCENT)
        WindowCompat.setDecorFitsSystemWindows(window, false)
        window.attributes = window.attributes.apply {
            layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
        }
        hideSystemBars()
        setImeEditorInfoFields(
            InputType.TYPE_CLASS_TEXT,
            EditorInfo.IME_ACTION_DONE,
            EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_FULLSCREEN,
        )
    }

    /**
     * winit drops editor actions, so the keyboard's Done key reaches the shell as Enter. The text input
     * turns Enter keys into editor actions, so Enter goes straight to native code rather than through the views.
     */
    override fun onEditorAction(action: Int) {
        onKeyDown(KeyEvent.KEYCODE_ENTER, KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ENTER))
        onKeyUp(KeyEvent.KEYCODE_ENTER, KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_ENTER))
    }

    /** The home screen opens the shell's window, which a running game's own window covers. */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        if (!intent.hasCategory(Intent.CATEGORY_HOME)) GuestSlot.of(this, 0).show(this)
    }

    /** The system shows its bars again when focus returns, so hide them each time. */
    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        synchronized(this) {
            focused = hasFocus
            if (!hasFocus && vibrating) vibrate(intArrayOf())
        }
        if (hasFocus) hideSystemBars()
        Home.emit(if (hasFocus) "focus" else "blur")
    }

    @Suppress("DEPRECATION")
    @Synchronized
    fun vibrate(pattern: IntArray): Boolean {
        val motor = vibrator ?: return false
        if (!motor.hasVibrator()) return false
        if (pattern.indices.none { it % 2 == 0 && pattern[it] > 0 }) {
            if (vibrating) motor.cancel()
            vibrating = false
            return true
        }
        if (!focused) return false
        val timings = LongArray(pattern.size + 1) { if (it == 0) 0 else pattern[it - 1].toLong() }
        motor.vibrate(VibrationEffect.createWaveform(timings, -1), touchAttributes)
        vibrating = true
        return true
    }

    private fun hideSystemBars() {
        WindowCompat.getInsetsController(window, window.decorView).apply {
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            hide(WindowInsetsCompat.Type.systemBars())
        }
    }

    override fun onDestroy() {
        if (created === this) {
            created = null
        }
        super.onDestroy()
    }

    /** Wakes the shell's event loop, which would otherwise not look at the keyboard's text until other input arrives. */
    override fun stateChanged(newState: State, dismissed: Boolean) {
        super.stateChanged(newState, dismissed)
        textChanged()
    }

    /** Connects the system keyboard to [view], or back to the shell's own window when null. */
    private fun connectKeyboard(view: View?) {
        try {
            val handle = GameActivity::class.java.getDeclaredField("nativeHandle").apply { isAccessible = true }
            val own = InputEnabledSurfaceView::class.java.getDeclaredField("mInputConnection").apply { isAccessible = true }
            val info = imeEditorInfo
            keyboard = view?.let { InputConnection(this, it, TextInputSettings(info, info.inputType == 0)).setListener(this) }
            setInputConnectionNative(handle.getLong(null), keyboard ?: own.get(mSurfaceView) as InputConnection)
        } catch (e: ReflectiveOperationException) {
            throw IllegalStateException(e)
        }
    }

    /**
     * Shows the system picker for files to open, a folder, or a file to save. The shell opens what it picks by
     * path, so the user grants access to all files first.
     */
    fun pick(kind: String, multiple: Boolean, suggestedName: String?) {
        runOnUiThread {
            val intent = when (kind) {
                "directory" -> Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
                "save" -> Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                    .setType("*/*").putExtra(Intent.EXTRA_TITLE, suggestedName)
                else -> Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                    .setType("*/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE, multiple)
            }
            pickIntent = intent
            if (Environment.isExternalStorageManager()) {
                documents.launch(intent)
            } else {
                access.launch(Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.fromParts("package", packageName, null)))
            }
        }
    }

    /** The filesystem path of a document from local storage or Downloads, or null for one only its provider serves. */
    private fun path(uri: Uri): String? {
        val id = if (DocumentsContract.isDocumentUri(this, uri)) {
            DocumentsContract.getDocumentId(uri)
        } else {
            DocumentsContract.getTreeDocumentId(uri)
        }
        return when (uri.authority) {
            "com.android.externalstorage.documents" -> {
                if (':' !in id) {
                    return null
                }
                val volume = id.substringBefore(':')
                val relative = id.substringAfter(':')
                val root = if (volume == "primary") Environment.getExternalStorageDirectory().path else "/storage/$volume"
                if (relative.isEmpty()) root else "$root/$relative"
            }
            "com.android.providers.downloads.documents" -> when {
                id.startsWith("raw:") -> id.removePrefix("raw:")
                id == "downloads" -> Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS).path
                else -> @Suppress("DEPRECATION") contentResolver.query(
                    MediaStore.Files.getContentUri("external"),
                    arrayOf(MediaStore.MediaColumns.DATA),
                    "${MediaStore.MediaColumns._ID}=?",
                    arrayOf(id.substringAfter(':')),
                    null,
                )?.use { if (it.moveToFirst()) it.getString(0) else null }
            }
            else -> null
        }
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean = Gamepads.dispatch(event) || super.dispatchKeyEvent(event)

    override fun dispatchGenericMotionEvent(event: MotionEvent): Boolean =
        Gamepads.dispatch(event) || super.dispatchGenericMotionEvent(event)

    companion object {
        @Volatile
        private var created: ShellActivity? = null

        /**
         * Moves the system keyboard to [view], a window the shell is drawn into, or back to the shell's own
         * window when null. The keyboard's typing keeps reaching the shell through GameActivity's text input.
         */
        @JvmStatic
        fun typeIn(view: View?) {
            created?.connectKeyboard(view)
        }

        /** The shell's activity, which views the keyboard types into belong to. */
        @JvmStatic
        fun current(): ShellActivity? = created

        @JvmStatic
        fun emulatorNotInstalled(packageName: String) {
            val activity = created ?: return
            activity.runOnUiThread {
                if (activity.isFinishing || activity.isDestroyed) return@runOnUiThread
                val listing = Uri.parse("https://play.google.com/store/apps/details").buildUpon()
                    .appendQueryParameter("id", packageName).build()
                try {
                    activity.startActivity(Intent(Intent.ACTION_VIEW, listing).setPackage("com.android.vending"))
                } catch (_: ActivityNotFoundException) {
                    try {
                        activity.startActivity(Intent(Intent.ACTION_VIEW, listing))
                    } catch (e: ActivityNotFoundException) {
                        Log.w("Polymer", "Cannot open the Play Store listing for $packageName", e)
                    }
                }
            }
        }

        /** The connection for the keyboard shown in a window from [typeIn], or null while it is hidden. */
        @JvmStatic
        fun keyboard(info: EditorInfo): InputConnection? {
            val keyboard = created?.keyboard?.takeIf { it.softKeyboardActive } ?: return null
            GameTextInput.copyEditorInfo(keyboard.editorInfo, info)
            return keyboard
        }

        @JvmStatic
        private external fun textChanged()

        @JvmStatic
        private external fun picked(paths: Array<String>)
    }
}

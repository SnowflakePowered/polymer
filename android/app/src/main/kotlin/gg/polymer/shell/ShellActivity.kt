package gg.polymer.shell

import android.content.Intent
import android.graphics.PixelFormat
import android.net.Uri
import android.os.Bundle
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.Settings
import android.text.InputType
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.google.androidgamesdk.GameActivity
import com.google.androidgamesdk.gametextinput.GameTextInput
import com.google.androidgamesdk.gametextinput.InputConnection
import com.google.androidgamesdk.gametextinput.State
import gg.polymer.input.Gamepads
import com.google.androidgamesdk.gametextinput.Settings as TextInputSettings

/**
 * The shell's window, fullscreen. Gamepads go to Polymer's input hub instead of winit. The system keyboard
 * stays docked below the shell, so the theme's text field remains in view.
 */
open class ShellActivity : GameActivity() {
    private var pickRequest = 0L
    private var pickIntent: Intent? = null
    private var keyboard: InputConnection? = null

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

    /** The system shows its bars again when focus returns, so hide them each time. */
    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) {
            hideSystemBars()
        }
    }

    private fun hideSystemBars() {
        WindowCompat.getInsetsController(window, window.decorView).apply {
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            hide(WindowInsetsCompat.Type.systemBars())
        }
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
    @Suppress("DEPRECATION")
    fun pick(request: Long, kind: String, multiple: Boolean, suggestedName: String?) {
        runOnUiThread {
            pickRequest = request
            val intent = when (kind) {
                "directory" -> Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
                "save" -> Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                    .setType("*/*").putExtra(Intent.EXTRA_TITLE, suggestedName)
                else -> Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                    .setType("*/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE, multiple)
            }
            pickIntent = intent
            if (Environment.isExternalStorageManager()) {
                startActivityForResult(intent, REQUEST_DOCUMENT)
            } else {
                startActivityForResult(
                    Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.fromParts("package", packageName, null)),
                    REQUEST_ACCESS,
                )
            }
        }
    }

    @Deprecated("Deprecated in Java")
    @Suppress("DEPRECATION")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        val intent = pickIntent
        if (requestCode == REQUEST_ACCESS && intent != null && Environment.isExternalStorageManager()) {
            startActivityForResult(intent, REQUEST_DOCUMENT)
            return
        }
        if (requestCode != REQUEST_ACCESS && requestCode != REQUEST_DOCUMENT) {
            return
        }
        val uris = when {
            requestCode != REQUEST_DOCUMENT || resultCode != RESULT_OK || data == null -> emptyList()
            data.clipData != null -> data.clipData!!.let { clip -> List(clip.itemCount) { clip.getItemAt(it).uri } }
            else -> listOfNotNull(data.data)
        }
        picked(pickRequest, uris.mapNotNull(::path).joinToString("\u0000"))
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
        private const val REQUEST_ACCESS = 1
        private const val REQUEST_DOCUMENT = 2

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
        private external fun picked(request: Long, paths: String)
    }
}

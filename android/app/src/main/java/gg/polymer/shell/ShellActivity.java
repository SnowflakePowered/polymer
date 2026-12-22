package gg.polymer.shell;

import android.content.ClipData;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.PixelFormat;
import android.net.Uri;
import android.os.Bundle;
import android.os.Environment;
import android.provider.DocumentsContract;
import android.provider.MediaStore;
import android.provider.Settings;
import android.text.InputType;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;

import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.core.view.WindowInsetsControllerCompat;

import com.google.androidgamesdk.GameActivity;
import com.google.androidgamesdk.gametextinput.GameTextInput;
import com.google.androidgamesdk.gametextinput.InputConnection;
import com.google.androidgamesdk.gametextinput.State;

import gg.polymer.input.Gamepads;

import java.lang.reflect.Field;
import java.util.ArrayList;
import java.util.List;

/**
 * The shell's window, fullscreen. Gamepads go to Polymer's input hub instead of winit. The system keyboard
 * stays docked below the shell, so the theme's text field remains in view.
 */
public class ShellActivity extends GameActivity {
    private static final int REQUEST_ACCESS = 1;
    private static final int REQUEST_DOCUMENT = 2;

    private static ShellActivity created;

    private long pickRequest;
    private Intent pickIntent;
    private InputConnection keyboard;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        created = this;
        mSurfaceView.getHolder().setFormat(PixelFormat.TRANSLUCENT);
        Window window = getWindow();
        WindowCompat.setDecorFitsSystemWindows(window, false);
        WindowManager.LayoutParams attributes = window.getAttributes();
        attributes.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
        window.setAttributes(attributes);
        hideSystemBars();
        setImeEditorInfoFields(InputType.TYPE_CLASS_TEXT, EditorInfo.IME_ACTION_DONE,
                EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_FLAG_NO_FULLSCREEN);
    }

    /**
     * winit drops editor actions, so the keyboard's Done key reaches the shell as Enter. The text input
     * turns Enter keys into editor actions, so Enter goes straight to native code rather than through the views.
     */
    @Override
    public void onEditorAction(int action) {
        onKeyDown(KeyEvent.KEYCODE_ENTER, new KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ENTER));
        onKeyUp(KeyEvent.KEYCODE_ENTER, new KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_ENTER));
    }

    /** The system shows its bars again when focus returns, so hide them each time. */
    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) {
            hideSystemBars();
        }
    }

    private void hideSystemBars() {
        WindowInsetsControllerCompat controller = WindowCompat.getInsetsController(getWindow(), getWindow().getDecorView());
        controller.setSystemBarsBehavior(WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
        controller.hide(WindowInsetsCompat.Type.systemBars());
    }

    /** Wakes the shell's event loop, which would otherwise not look at the keyboard's text until other input arrives. */
    @Override
    public void stateChanged(State newState, boolean dismissed) {
        super.stateChanged(newState, dismissed);
        textChanged();
    }

    private static native void textChanged();

    /**
     * Moves the system keyboard to {@code view}, a window the shell is drawn into, or back to the shell's own
     * window when null. The keyboard's typing keeps reaching the shell through GameActivity's text input.
     */
    public static void typeIn(View view) {
        ShellActivity activity = created;
        if (activity == null) {
            return;
        }
        try {
            Field handle = GameActivity.class.getDeclaredField("nativeHandle");
            handle.setAccessible(true);
            Field own = InputEnabledSurfaceView.class.getDeclaredField("mInputConnection");
            own.setAccessible(true);
            EditorInfo info = activity.getImeEditorInfo();
            activity.keyboard = view == null ? null
                    : new InputConnection(activity, view, new com.google.androidgamesdk.gametextinput.Settings(info, info.inputType == 0)).setListener(activity);
            activity.setInputConnectionNative(handle.getLong(null), view == null ? (InputConnection) own.get(activity.mSurfaceView) : activity.keyboard);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
    }

    /** The shell's activity, which views the keyboard types into belong to. */
    public static ShellActivity current() {
        return created;
    }

    /** The connection for the keyboard shown in a window from {@link #typeIn}, or null while it is hidden. */
    public static InputConnection keyboard(EditorInfo info) {
        ShellActivity activity = created;
        InputConnection keyboard = activity == null ? null : activity.keyboard;
        if (keyboard == null || !keyboard.getSoftKeyboardActive()) {
            return null;
        }
        GameTextInput.copyEditorInfo(keyboard.getEditorInfo(), info);
        return keyboard;
    }

    /**
     * Shows the system picker for files to open, a folder, or a file to save. The shell opens what it picks by
     * path, so the user grants access to all files first.
     */
    public void pick(long request, String kind, boolean multiple, String suggestedName) {
        runOnUiThread(() -> {
            pickRequest = request;
            if (kind.equals("directory")) {
                pickIntent = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
            } else if (kind.equals("save")) {
                pickIntent = new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                        .setType("*/*").putExtra(Intent.EXTRA_TITLE, suggestedName);
            } else {
                pickIntent = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                        .setType("*/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE, multiple);
            }
            if (Environment.isExternalStorageManager()) {
                startActivityForResult(pickIntent, REQUEST_DOCUMENT);
            } else {
                startActivityForResult(new Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                        Uri.fromParts("package", getPackageName(), null)), REQUEST_ACCESS);
            }
        });
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == REQUEST_ACCESS && Environment.isExternalStorageManager()) {
            startActivityForResult(pickIntent, REQUEST_DOCUMENT);
            return;
        }
        if (requestCode != REQUEST_ACCESS && requestCode != REQUEST_DOCUMENT) {
            return;
        }
        List<String> paths = new ArrayList<>();
        if (requestCode == REQUEST_DOCUMENT && resultCode == RESULT_OK && data != null) {
            ClipData clip = data.getClipData();
            for (int i = 0; clip != null && i < clip.getItemCount(); i++) {
                paths.add(path(clip.getItemAt(i).getUri()));
            }
            if (clip == null && data.getData() != null) {
                paths.add(path(data.getData()));
            }
        }
        paths.removeIf(path -> path == null);
        picked(pickRequest, String.join("\0", paths));
    }

    /** The filesystem path of a document from local storage or Downloads, or null for one only its provider serves. */
    private String path(Uri uri) {
        String id = DocumentsContract.isDocumentUri(this, uri)
                ? DocumentsContract.getDocumentId(uri) : DocumentsContract.getTreeDocumentId(uri);
        int colon = id.indexOf(':');
        if (uri.getAuthority().equals("com.android.externalstorage.documents") && colon >= 0) {
            String volume = id.substring(0, colon);
            String root = volume.equals("primary")
                    ? Environment.getExternalStorageDirectory().getPath() : "/storage/" + volume;
            return colon + 1 == id.length() ? root : root + "/" + id.substring(colon + 1);
        }
        if (uri.getAuthority().equals("com.android.providers.downloads.documents")) {
            if (id.startsWith("raw:")) {
                return id.substring(4);
            }
            if (id.equals("downloads")) {
                return Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS).getPath();
            }
            try (Cursor cursor = getContentResolver().query(MediaStore.Files.getContentUri("external"),
                    new String[] { MediaStore.MediaColumns.DATA }, MediaStore.MediaColumns._ID + "=?",
                    new String[] { id.substring(colon + 1) }, null)) {
                return cursor != null && cursor.moveToFirst() ? cursor.getString(0) : null;
            }
        }
        return null;
    }

    private static native void picked(long request, String paths);

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        return Gamepads.dispatch(event) || super.dispatchKeyEvent(event);
    }

    @Override
    public boolean dispatchGenericMotionEvent(MotionEvent event) {
        return Gamepads.dispatch(event) || super.dispatchGenericMotionEvent(event);
    }
}

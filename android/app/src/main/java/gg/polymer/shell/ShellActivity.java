package gg.polymer.shell;

import android.os.Bundle;
import android.text.InputType;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.Window;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;

import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.core.view.WindowInsetsControllerCompat;

import com.google.androidgamesdk.GameActivity;
import com.google.androidgamesdk.gametextinput.State;

import gg.polymer.input.Gamepads;

/**
 * The shell's window, fullscreen. Gamepads go to Polymer's input hub instead of winit. The system keyboard
 * stays docked below the shell, so the theme's text field remains in view.
 */
public class ShellActivity extends GameActivity {
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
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

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        return Gamepads.dispatch(event) || super.dispatchKeyEvent(event);
    }

    @Override
    public boolean dispatchGenericMotionEvent(MotionEvent event) {
        return Gamepads.dispatch(event) || super.dispatchGenericMotionEvent(event);
    }
}

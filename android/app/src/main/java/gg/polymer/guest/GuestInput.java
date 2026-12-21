package gg.polymer.guest;

import android.view.KeyEvent;
import android.view.MotionEvent;

import java.lang.reflect.Method;
import java.util.Map;

/** Delivers the session's virtual pads, as Android keycodes and axes, through the emulator's own input entry points. */
final class GuestInput {
    private static final Map<Integer, Integer> WIIMOTE = Map.of(
            KeyEvent.KEYCODE_BUTTON_A, 18, KeyEvent.KEYCODE_BUTTON_B, 19,
            KeyEvent.KEYCODE_BUTTON_X, 20, KeyEvent.KEYCODE_BUTTON_Y, 21,
            KeyEvent.KEYCODE_BUTTON_START, 22, KeyEvent.KEYCODE_BUTTON_SELECT, 23);
    private static final Map<Integer, Integer> NUNCHUK = Map.of(MotionEvent.AXIS_X, 14, MotionEvent.AXIS_Y, 15);
    private static final int PPSSPP_PAD = 10;

    private final String packageName;
    private final ClassLoader loader;
    private Object target;
    private Method control;
    private Method keyDown;
    private Method keyUp;
    private Method axis;
    private boolean bound;

    private GuestInput(String packageName, ClassLoader loader) {
        this.packageName = packageName;
        this.loader = loader;
    }

    /** Binds the entry points at the first input, once the emulator's core is loaded. */
    private void bind() throws ReflectiveOperationException {
        if (bound) {
            return;
        }
        bound = true;
        if (packageName.equals("org.dolphinemu.dolphinemu")) {
            Class<?> overrider = loader.loadClass("org.dolphinemu.dolphinemu.features.input.model.InputOverrider");
            target = overrider.getField("INSTANCE").get(null);
            overrider.getMethod("registerWii", int.class).invoke(target, 0);
            control = overrider.getMethod("setControlState", int.class, int.class, double.class);
        } else if (packageName.equals("org.ppsspp.ppsspp")) {
            Class<?> nativeApp = loader.loadClass("org.ppsspp.ppsspp.NativeApp");
            keyDown = nativeApp.getMethod("keyDown", int.class, int.class, boolean.class);
            keyUp = nativeApp.getMethod("keyUp", int.class, int.class);
            axis = nativeApp.getMethod("joystickAxis", int.class, int[].class, float[].class, int.class);
        } else {
            throw new ClassNotFoundException("no input entry point for " + packageName);
        }
    }

    static void start(String session, String packageName, ClassLoader loader) {
        listen(session, new GuestInput(packageName, loader));
    }

    private static native void listen(String session, GuestInput adapter);

    void button(int player, int keyCode, boolean down) throws ReflectiveOperationException {
        bind();
        if (control != null) {
            Integer id = WIIMOTE.get(keyCode);
            if (player == 0 && id != null) {
                control.invoke(target, 0, id, down ? 1.0 : 0.0);
            }
        } else if (down) {
            keyDown.invoke(null, PPSSPP_PAD + player, keyCode, false);
        } else {
            keyUp.invoke(null, PPSSPP_PAD + player, keyCode);
        }
    }

    void axis(int player, int code, float value) throws ReflectiveOperationException {
        bind();
        if (control != null) {
            Integer id = NUNCHUK.get(code);
            if (player == 0 && id != null) {
                control.invoke(target, 0, id, (double) (code == MotionEvent.AXIS_Y ? -value : value));
            }
        } else {
            axis.invoke(null, PPSSPP_PAD + player, new int[]{code}, new float[]{value}, 1);
        }
    }
}

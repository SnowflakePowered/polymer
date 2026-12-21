package gg.polymer.input;

import android.content.Context;
import android.hardware.input.InputManager;
import android.os.CombinedVibration;
import android.os.Handler;
import android.os.Looper;
import android.os.VibrationEffect;
import android.os.VibratorManager;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;

import java.util.Objects;

/** Reports gamepads to {@code polymer-input-android} and hands it their events from Polymer's windows. */
public final class Gamepads {
    private static final int[] AXES = {
            MotionEvent.AXIS_X, MotionEvent.AXIS_Y, MotionEvent.AXIS_Z, MotionEvent.AXIS_RZ,
            MotionEvent.AXIS_LTRIGGER, MotionEvent.AXIS_RTRIGGER, MotionEvent.AXIS_BRAKE, MotionEvent.AXIS_GAS,
            MotionEvent.AXIS_HAT_X, MotionEvent.AXIS_HAT_Y};
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static InputManager.InputDeviceListener listener;

    private Gamepads() {
    }

    static void start(Context context) {
        MAIN.post(() -> {
            if (listener != null) {
                return;
            }
            InputManager manager = Objects.requireNonNull(context.getSystemService(InputManager.class));
            listener = new InputManager.InputDeviceListener() {
                @Override
                public void onInputDeviceAdded(int id) {
                    report(manager.getInputDevice(id));
                }

                @Override
                public void onInputDeviceRemoved(int id) {
                    disconnected(id);
                }

                @Override
                public void onInputDeviceChanged(int id) {
                    disconnected(id);
                    report(manager.getInputDevice(id));
                }
            };
            manager.registerInputDeviceListener(listener, MAIN);
            for (int id : manager.getInputDeviceIds()) {
                report(manager.getInputDevice(id));
            }
        });
    }

    static void stop(Context context) {
        MAIN.post(() -> {
            if (listener != null) {
                Objects.requireNonNull(context.getSystemService(InputManager.class)).unregisterInputDeviceListener(listener);
                listener = null;
            }
        });
    }

    static void vibrate(Context context, int id, int low, int high, int durationMs) {
        InputDevice device = InputDevice.getDevice(id);
        if (device == null) {
            return;
        }
        VibratorManager vibrators = device.getVibratorManager();
        int amplitude = Math.max(low, high) * 255 / 65535;
        if (amplitude == 0 || durationMs == 0) {
            vibrators.cancel();
        } else {
            vibrators.vibrate(CombinedVibration.createParallel(VibrationEffect.createOneShot(durationMs, amplitude)));
        }
    }

    private static boolean gamepad(int sources) {
        return (sources & InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD
                || (sources & InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK;
    }

    private static void report(InputDevice device) {
        if (device == null || device.isVirtual() || !gamepad(device.getSources())) {
            return;
        }
        connected(device.getId(), device.getDescriptor(), device.getName(), device.getVendorId(), device.getProductId(),
                device.getVibratorManager().getVibratorIds().length > 0);
    }

    /** Takes a gamepad key from a Polymer window. Returns whether Polymer consumed it. */
    public static boolean dispatch(KeyEvent event) {
        if (!gamepad(event.getSource())) {
            return false;
        }
        if (event.getRepeatCount() > 0) {
            return true;
        }
        return key(event.getDeviceId(), event.getKeyCode(), event.getAction() == KeyEvent.ACTION_DOWN);
    }

    /** Takes a joystick motion from a Polymer window. Returns whether Polymer consumed it. */
    public static boolean dispatch(MotionEvent event) {
        if ((event.getSource() & InputDevice.SOURCE_JOYSTICK) != InputDevice.SOURCE_JOYSTICK || event.getAction() != MotionEvent.ACTION_MOVE) {
            return false;
        }
        float[] values = new float[AXES.length];
        for (int i = 0; i < AXES.length; i++) {
            values[i] = event.getAxisValue(AXES[i]);
        }
        return axes(event.getDeviceId(), values);
    }

    private static native void connected(int id, String descriptor, String name, int vendor, int product, boolean vibrator);

    private static native void disconnected(int id);

    private static native boolean key(int id, int keyCode, boolean down);

    private static native boolean axes(int id, float[] values);
}

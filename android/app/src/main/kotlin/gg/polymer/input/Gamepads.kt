package gg.polymer.input

import android.content.Context
import android.hardware.input.InputManager
import android.os.Build
import android.os.CombinedVibration
import android.os.Handler
import android.os.Looper
import android.os.VibrationEffect
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent

/** Reports gamepads to `polymer-input-android` and hands it their events from Polymer's windows. */
object Gamepads {
    private val AXES = intArrayOf(
        MotionEvent.AXIS_X, MotionEvent.AXIS_Y, MotionEvent.AXIS_Z, MotionEvent.AXIS_RZ,
        MotionEvent.AXIS_LTRIGGER, MotionEvent.AXIS_RTRIGGER, MotionEvent.AXIS_BRAKE, MotionEvent.AXIS_GAS,
        MotionEvent.AXIS_HAT_X, MotionEvent.AXIS_HAT_Y,
    )
    private val MAIN = Handler(Looper.getMainLooper())
    private var listener: InputManager.InputDeviceListener? = null

    @JvmStatic
    fun start(context: Context) {
        MAIN.post {
            if (listener != null) {
                return@post
            }
            val manager = context.getSystemService(InputManager::class.java)
            val added = object : InputManager.InputDeviceListener {
                override fun onInputDeviceAdded(id: Int) {
                    report(manager.getInputDevice(id))
                }

                override fun onInputDeviceRemoved(id: Int) {
                    disconnected(id)
                }

                override fun onInputDeviceChanged(id: Int) {
                    disconnected(id)
                    report(manager.getInputDevice(id))
                }
            }
            listener = added
            manager.registerInputDeviceListener(added, MAIN)
            manager.inputDeviceIds.forEach { report(manager.getInputDevice(it)) }
        }
    }

    @JvmStatic
    fun stop(context: Context) {
        MAIN.post {
            listener?.let { context.getSystemService(InputManager::class.java).unregisterInputDeviceListener(it) }
            listener = null
        }
    }

    @JvmStatic
    @Suppress("DEPRECATION")
    fun vibrate(id: Int, low: Int, high: Int, durationMs: Int) {
        val device = InputDevice.getDevice(id) ?: return
        val amplitude = maxOf(low, high) * 255 / 65535
        val effect = VibrationEffect.createOneShot(durationMs.toLong(), amplitude).takeIf { amplitude != 0 && durationMs != 0 }
        when {
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && effect == null -> device.vibratorManager.cancel()
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.S -> device.vibratorManager.vibrate(CombinedVibration.createParallel(effect!!))
            effect == null -> device.vibrator.cancel()
            else -> device.vibrator.vibrate(effect)
        }
    }

    @Suppress("DEPRECATION")
    private fun vibrates(device: InputDevice) = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        device.vibratorManager.vibratorIds.isNotEmpty()
    } else {
        device.vibrator.hasVibrator()
    }

    private fun Int.has(source: Int) = this and source == source

    private fun gamepad(sources: Int) = sources.has(InputDevice.SOURCE_GAMEPAD) || sources.has(InputDevice.SOURCE_JOYSTICK)

    private fun report(device: InputDevice?) {
        if (device == null || device.isVirtual || !gamepad(device.sources)) {
            return
        }
        connected(
            device.id, device.descriptor, device.name, device.vendorId, device.productId,
            vibrates(device),
        )
    }

    /** Takes a gamepad key from a Polymer window. Returns whether Polymer consumed it. */
    @JvmStatic
    fun dispatch(event: KeyEvent): Boolean = when {
        !gamepad(event.source) -> false
        event.repeatCount > 0 -> true
        else -> key(event.deviceId, event.keyCode, event.action == KeyEvent.ACTION_DOWN)
    }

    /** Takes a joystick motion from a Polymer window. Returns whether Polymer consumed it. */
    @JvmStatic
    fun dispatch(event: MotionEvent): Boolean {
        if (!event.source.has(InputDevice.SOURCE_JOYSTICK) || event.action != MotionEvent.ACTION_MOVE) {
            return false
        }
        return axes(event.deviceId, FloatArray(AXES.size) { event.getAxisValue(AXES[it]) })
    }

    @JvmStatic
    private external fun connected(id: Int, descriptor: String, name: String, vendor: Int, product: Int, vibrator: Boolean)

    @JvmStatic
    private external fun disconnected(id: Int)

    @JvmStatic
    private external fun key(id: Int, keyCode: Int, down: Boolean): Boolean

    @JvmStatic
    private external fun axes(id: Int, values: FloatArray): Boolean
}

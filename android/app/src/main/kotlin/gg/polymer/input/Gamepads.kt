package gg.polymer.input

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.hardware.display.DisplayManager
import android.hardware.input.InputManager
import android.os.Build
import android.os.CombinedVibration
import android.os.Handler
import android.os.Looper
import android.os.VibrationEffect
import android.view.Display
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
    private val MOTION = intArrayOf(Sensor.TYPE_ACCELEROMETER, Sensor.TYPE_GYROSCOPE)
    private var listener: InputManager.InputDeviceListener? = null
    private var sensors: SensorManager? = null
    private var display: Display? = null
    private var motion: Pair<Int, SensorEventListener>? = null

    @JvmStatic
    fun start(context: Context) {
        MAIN.post {
            if (listener != null) {
                return@post
            }
            val manager = context.getSystemService(InputManager::class.java)
            sensors = context.getSystemService(SensorManager::class.java)
            display = context.getSystemService(DisplayManager::class.java).getDisplay(Display.DEFAULT_DISPLAY)
            val added = object : InputManager.InputDeviceListener {
                override fun onInputDeviceAdded(id: Int) {
                    report(manager.getInputDevice(id))
                }

                override fun onInputDeviceRemoved(id: Int) {
                    forget(id)
                }

                override fun onInputDeviceChanged(id: Int) {
                    forget(id)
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
            motion?.let { forget(it.first) }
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
        val moves = motion == null && !sensing(device) && MOTION.all { sensors?.getDefaultSensor(it) != null }
        connected(
            device.id, device.descriptor, device.name, device.vendorId, device.productId,
            vibrates(device), moves,
        )
        if (moves) {
            follow(device.id)
        }
    }

    private fun sensing(device: InputDevice) =
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && device.sensorManager.getSensorList(Sensor.TYPE_ALL).isNotEmpty()

    /**
     * Reads the device's own motion sensors for gamepad `id`, the first without sensors of its own: on a
     * handheld, its built-in controls, which move with it. Android calls those external too.
     */
    private fun follow(id: Int) {
        val manager = sensors ?: return
        val listener = object : SensorEventListener {
            override fun onSensorChanged(event: SensorEvent) {
                sensor(id, event.sensor.type == Sensor.TYPE_GYROSCOPE, display?.rotation ?: 0, event.values, event.timestamp)
            }

            override fun onAccuracyChanged(sensor: Sensor, accuracy: Int) = Unit
        }
        MOTION.forEach { manager.registerListener(listener, manager.getDefaultSensor(it), SensorManager.SENSOR_DELAY_GAME, MAIN) }
        motion = id to listener
    }

    private fun forget(id: Int) {
        motion?.takeIf { it.first == id }?.let {
            sensors?.unregisterListener(it.second)
            motion = null
        }
        disconnected(id)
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
    private external fun connected(id: Int, descriptor: String, name: String, vendor: Int, product: Int, vibrator: Boolean, motion: Boolean)

    @JvmStatic
    private external fun disconnected(id: Int)

    @JvmStatic
    private external fun key(id: Int, keyCode: Int, down: Boolean): Boolean

    @JvmStatic
    private external fun axes(id: Int, values: FloatArray): Boolean

    @JvmStatic
    private external fun sensor(id: Int, gyroscope: Boolean, rotation: Int, values: FloatArray, timestamp: Long)
}

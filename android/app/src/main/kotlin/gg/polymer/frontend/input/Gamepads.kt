package gg.polymer.frontend.input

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
import gg.polymer.frontend.system.Home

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
    private val motions = HashMap<Int, Pair<SensorManager, SensorEventListener>>()
    private var attached: Int? = null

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
            motions.keys.toList().forEach(::forget)
        }
    }

    @JvmStatic
    @Suppress("DEPRECATION")
    fun vibrate(id: Int, low: Int, high: Int, durationMs: Int) {
        val device = InputDevice.getDevice(id) ?: return
        val amplitude = maxOf(low, high) * 255 / 65535
        val effect = if (amplitude > 0 && durationMs > 0) VibrationEffect.createOneShot(durationMs.toLong(), amplitude) else null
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
        val own = ownSensors(device)
        val moves = own == null && attached == null && MOTION.all { sensors?.getDefaultSensor(it) != null }
        connected(
            device.id, device.descriptor, device.name, device.vendorId, device.productId,
            vibrates(device), own != null || moves,
        )
        when {
            own != null -> follow(device.id, own, false)
            moves -> {
                attached = device.id
                follow(device.id, sensors!!, true)
            }
        }
    }

    /** The gamepad's own motion sensors, which Android 12 and later expose. */
    private fun ownSensors(device: InputDevice) = device.takeIf { Build.VERSION.SDK_INT >= Build.VERSION_CODES.S }
        ?.sensorManager
        ?.takeIf { manager -> MOTION.any { manager.getDefaultSensor(it) != null } }

    /**
     * Reads motion for gamepad `id` from `manager`: the gamepad's own sensors, or, `attached`, the device's,
     * for the first gamepad without sensors of its own. On a handheld that is its built-in controls, which
     * move with it; Android calls those external too.
     */
    private fun follow(id: Int, manager: SensorManager, attached: Boolean) {
        val listener = object : SensorEventListener {
            override fun onSensorChanged(event: SensorEvent) {
                val gyroscope = event.sensor.type == Sensor.TYPE_GYROSCOPE
                sensor(id, gyroscope, attached, display?.rotation ?: 0, event.values, event.timestamp)
            }

            override fun onAccuracyChanged(sensor: Sensor, accuracy: Int) = Unit
        }
        for (type in MOTION) {
            manager.getDefaultSensor(type)?.let { manager.registerListener(listener, it, SensorManager.SENSOR_DELAY_GAME, MAIN) }
        }
        motions[id] = manager to listener
    }

    private fun forget(id: Int) {
        motions.remove(id)?.let { (manager, listener) -> manager.unregisterListener(listener) }
        if (attached == id) {
            attached = null
        }
        disconnected(id)
    }

    /** Takes a gamepad key from a Polymer window. Returns whether Polymer consumed it. */
    @JvmStatic
    fun dispatch(event: KeyEvent): Boolean = when {
        Home.back(event) -> true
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
    private external fun sensor(id: Int, gyroscope: Boolean, attached: Boolean, rotation: Int, values: FloatArray, timestamp: Long)
}

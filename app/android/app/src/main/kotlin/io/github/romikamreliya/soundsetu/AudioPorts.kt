package io.github.romikamreliya.soundsetu

import android.content.Context
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import kotlin.concurrent.thread
import kotlin.math.roundToInt

/**
 * Tells the Rust engine which microphones and speakers this phone has, now and when it changes. Also
 * keeps the volume of the phone and of the app the same.
 */
object AudioPorts {
    // `app/rust/src/native.rs`
    @JvmStatic private external fun tell(ports: String)
    @JvmStatic private external fun tellVolume(percent: Int)
    @JvmStatic private external fun nextVolume(): Int

    init {
        System.loadLibrary("rust_lib_soundsetu")
    }

    private var audio: AudioManager? = null
    private var headsetMic = false
    private val main = Handler(Looper.getMainLooper())

    /** Stream and step that the engine knows. */
    private var known: Pair<Int, Int>? = null

    private val changes = object : AudioDeviceCallback() {
        override fun onAudioDevicesAdded(added: Array<out AudioDeviceInfo>?) = look()
        override fun onAudioDevicesRemoved(removed: Array<out AudioDeviceInfo>?) = look()
    }

    fun watch(context: Context) {
        if (audio != null) return
        audio = context.applicationContext.getSystemService(AudioManager::class.java)
        // this also calls `look` for everything that is there already
        audio?.registerAudioDeviceCallback(changes, null)
        thread(isDaemon = true, name = "soundsetu-volume") {
            while (true) {
                val percent = nextVolume()
                if (percent >= 0) main.post { setVolume(percent) }
            }
        }
    }

    /** The volume that the buttons of the phone change while SoundSetu plays. */
    private fun stream() =
        if (headsetMic) AudioManager.STREAM_VOICE_CALL else AudioManager.STREAM_MUSIC

    /** Tell the engine when the volume is not what it knows. */
    fun lookAtVolume() {
        val audio = audio ?: return
        // some devices, like TVs, have no volume of their own
        if (audio.isVolumeFixed) return
        val stream = stream()
        val now = stream to audio.getStreamVolume(stream)
        if (now == known) return
        known = now
        tellVolume((now.second * 100f / audio.getStreamMaxVolume(stream)).roundToInt())
    }

    private fun setVolume(percent: Int) {
        val audio = audio ?: return
        val stream = stream()
        val step = (percent * audio.getStreamMaxVolume(stream) / 100f).roundToInt()
        try {
            audio.setStreamVolume(stream, step, 0)
        } catch (e: SecurityException) {
            Log.w("SoundSetu", "cannot change the volume", e)
        }
        // Android may refuse, for example to protect the ears. Then the app shows what it is.
        known = if (audio.getStreamVolume(stream) == step) stream to step else null
        lookAtVolume()
    }

    private fun look() {
        val all = audio?.getDevices(AudioManager.GET_DEVICES_ALL) ?: return
        val lines = all.mapNotNull { d ->
            val (id, name) = about(d) ?: return@mapNotNull null
            val way = if (d.isSource) "in" else "out"
            val kind = if (d.type in BLUETOOTH) "bluetooth" else ""
            way + id to listOf(d.id, way, kind, "$way:$id", name).joinToString("\t")
        }
        tell(lines.distinctBy { it.first }.joinToString("\n") { it.second })
    }

    /** A name for the user, and an id that stays the same when the device is plugged in again. */
    private fun about(d: AudioDeviceInfo): Pair<String, String>? {
        val product = d.productName.toString().replace(Regex("\\s+"), " ").trim()
        return when (d.type) {
            AudioDeviceInfo.TYPE_BUILTIN_MIC -> {
                val place = if (Build.VERSION.SDK_INT >= 28) d.address else ""
                if (place == "back") "back" to "Back microphone" else "phone" to "Phone microphone"
            }
            AudioDeviceInfo.TYPE_BUILTIN_SPEAKER -> "phone" to "Loudspeaker"
            AudioDeviceInfo.TYPE_BUILTIN_EARPIECE -> "ear" to "Earpiece"
            AudioDeviceInfo.TYPE_WIRED_HEADSET,
            AudioDeviceInfo.TYPE_WIRED_HEADPHONES,
            -> "wired" to "Wired headset"
            AudioDeviceInfo.TYPE_USB_DEVICE,
            AudioDeviceInfo.TYPE_USB_HEADSET,
            AudioDeviceInfo.TYPE_USB_ACCESSORY,
            -> "usb:$product" to product.ifEmpty { "USB audio" }
            AudioDeviceInfo.TYPE_BLUETOOTH_A2DP,
            AudioDeviceInfo.TYPE_HEARING_AID,
            TYPE_BLE_HEADSET,
            TYPE_BLE_SPEAKER,
            -> "bluetooth:$product" to product.ifEmpty { "Bluetooth" }
            AudioDeviceInfo.TYPE_HDMI, AudioDeviceInfo.TYPE_HDMI_ARC -> "tv" to "TV or monitor"
            AudioDeviceInfo.TYPE_LINE_ANALOG,
            AudioDeviceInfo.TYPE_LINE_DIGITAL,
            AudioDeviceInfo.TYPE_AUX_LINE,
            -> "line" to "Audio cable"
            AudioDeviceInfo.TYPE_DOCK -> "dock" to "Dock"
            // as a speaker it is the same headset again, in the quality of phone calls
            AudioDeviceInfo.TYPE_BLUETOOTH_SCO ->
                if (d.isSource) "bluetooth:$product" to product.ifEmpty { "Bluetooth" } else null
            else -> null
        }
    }

    /** Turn the microphone of a Bluetooth headset on or off. Android does not do it by itself. */
    fun useHeadsetMic(on: Boolean) {
        val audio = audio ?: return
        if (on == headsetMic) return
        headsetMic = on
        audio.mode = if (on) AudioManager.MODE_IN_COMMUNICATION else AudioManager.MODE_NORMAL
        if (Build.VERSION.SDK_INT >= 31) {
            val headset = audio.availableCommunicationDevices.find { it.type in BLUETOOTH }
            if (on && headset != null) audio.setCommunicationDevice(headset)
            else audio.clearCommunicationDevice()
        } else {
            @Suppress("DEPRECATION")
            if (on) audio.startBluetoothSco() else audio.stopBluetoothSco()
        }
    }

    // `AudioDeviceInfo` has these names since Android 12
    private const val TYPE_BLE_HEADSET = 26
    private const val TYPE_BLE_SPEAKER = 27
    private val BLUETOOTH = setOf(
        AudioDeviceInfo.TYPE_BLUETOOTH_A2DP,
        AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
        AudioDeviceInfo.TYPE_HEARING_AID,
        TYPE_BLE_HEADSET,
        TYPE_BLE_SPEAKER,
    )
}

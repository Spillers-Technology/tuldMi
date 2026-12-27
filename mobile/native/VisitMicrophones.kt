package us.spillerstech.tuldmi

import android.content.Context
import android.content.IntentFilter
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Build
import android.os.SystemClock
import org.json.JSONArray
import org.json.JSONObject
import java.security.MessageDigest

internal class MicrophoneUnavailable(val autoResumeEligible: Boolean = false, val detail: String? = null) : Exception(detail)

internal data class MicrophoneOption(val id: String, val device: AudioDeviceInfo, val headset: Boolean)

/** The capture worker owns routing requests. Enumeration does not activate a mic. */
internal class VisitMicrophones(private val context: Context) {
    private val audio = checkNotNull(context.getSystemService(AudioManager::class.java))
    private var communicationOwned = false

    private fun bluetooth(device: AudioDeviceInfo): Boolean = device.type == AudioDeviceInfo.TYPE_BLUETOOTH_SCO ||
        device.type == AudioDeviceInfo.TYPE_BLE_HEADSET

    private fun option(device: AudioDeviceInfo, headset: Boolean): MicrophoneOption {
        val identity = "${device.type}\u0000${device.address}\u0000${device.productName}"
        val id = MessageDigest.getInstance("SHA-256").digest(identity.toByteArray()).joinToString("") { "%02x".format(it) }
        return MicrophoneOption(id, device, headset)
    }

    fun options(): List<MicrophoneOption> {
        val direct = audio.getDevices(AudioManager.GET_DEVICES_INPUTS).filter {
            it.type == AudioDeviceInfo.TYPE_BUILTIN_MIC || it.type == AudioDeviceInfo.TYPE_WIRED_HEADSET ||
                it.type == AudioDeviceInfo.TYPE_USB_DEVICE || it.type == AudioDeviceInfo.TYPE_USB_HEADSET ||
                it.type == AudioDeviceInfo.TYPE_USB_ACCESSORY
        }.map { option(it, false) }
        val communication = if (Build.VERSION.SDK_INT >= 31) audio.availableCommunicationDevices else
            audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS).toList()
        return (direct + communication.filter(::bluetooth).map { option(it, true) }).distinctBy { it.id }
    }

    fun find(id: String): MicrophoneOption? = options().firstOrNull { it.id == id }

    fun isReceiver(input: MicrophoneOption) = input.device.type in setOf(AudioDeviceInfo.TYPE_USB_DEVICE,
        AudioDeviceInfo.TYPE_USB_HEADSET, AudioDeviceInfo.TYPE_USB_ACCESSORY)

    fun snapshot(selected: String, activeName: String?): JSONObject = JSONObject().put("selected", selected)
        .put("active", activeName ?: JSONObject.NULL).put("options", JSONArray().apply {
            for (input in options()) put(JSONObject().put("id", input.id).put("name", name(input.device))
                .put("receiver", isReceiver(input)).put("channels", input.device.channelCounts.maxOrNull() ?: 0))
        })

    fun name(device: AudioDeviceInfo) = when (device.type) {
        AudioDeviceInfo.TYPE_BUILTIN_MIC -> "Phone microphone"
        AudioDeviceInfo.TYPE_WIRED_HEADSET -> "Wired headset microphone"
        else -> device.productName.toString().ifBlank { "External microphone" }
    }

    fun busy(): Boolean = audio.isMicrophoneMute || when (audio.mode) {
        AudioManager.MODE_IN_CALL, AudioManager.MODE_RINGTONE -> true
        AudioManager.MODE_IN_COMMUNICATION -> !communicationOwned
        else -> false
    }

    @Suppress("DEPRECATION")
    fun routeHeadset(input: MicrophoneOption, continuing: () -> Boolean) {
        if (!input.headset) return
        audio.mode = AudioManager.MODE_IN_COMMUNICATION
        communicationOwned = true
        if (Build.VERSION.SDK_INT >= 31) {
            if (!audio.setCommunicationDevice(input.device)) throw MicrophoneUnavailable()
            awaitRoute(continuing) { audio.communicationDevice?.id == input.device.id }
        } else {
            audio.startBluetoothSco()
            awaitRoute(continuing) {
                val state = context.registerReceiver(null, IntentFilter(AudioManager.ACTION_SCO_AUDIO_STATE_UPDATED))
                state?.getIntExtra(AudioManager.EXTRA_SCO_AUDIO_STATE, -1) == AudioManager.SCO_AUDIO_STATE_CONNECTED
            }
        }
    }

    private fun awaitRoute(continuing: () -> Boolean, ready: () -> Boolean) {
        val end = SystemClock.elapsedRealtime() + 5_000
        while (continuing() && !busy() && SystemClock.elapsedRealtime() < end) {
            if (ready()) return
            SystemClock.sleep(75)
        }
        throw MicrophoneUnavailable(busy())
    }

    fun matches(input: MicrophoneOption?, actual: AudioDeviceInfo?): Boolean {
        if (input == null) return true
        if (actual == null) return false
        if (!input.headset) return input.device.id == actual.id
        if (input.device.type != actual.type) return false
        return if (Build.VERSION.SDK_INT >= 31) audio.communicationDevice?.id == input.device.id else
            input.device.address == actual.address || input.device.address.isEmpty() || actual.address.isEmpty()
    }

    @Suppress("DEPRECATION")
    fun release() {
        if (!communicationOwned) return
        try {
            if (Build.VERSION.SDK_INT >= 31) audio.clearCommunicationDevice() else audio.stopBluetoothSco()
        } finally {
            audio.mode = AudioManager.MODE_NORMAL
            communicationOwned = false
        }
    }
}

package us.spillerstech.tuldmi

import android.annotation.SuppressLint
import android.content.Context
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.AudioTrack
import android.media.MediaRecorder
import android.os.Build
import android.os.SystemClock
import org.json.JSONObject
import kotlin.concurrent.thread
import kotlin.math.abs
import kotlin.math.sqrt

/** Foreground, memory-only, and independent of visit recording and transcription. */
internal class DualMicProbe(context: Context) {
    private class Run {
        @Volatile var stop = false
        @Volatile var discard = false
    }

    private data class Result(val message: String, val clips: List<ShortArray> = emptyList())

    private val microphones = VisitMicrophones(context)
    @Volatile private var run: Run? = null
    val busy get() = run != null
    @Volatile private var state = "idle"
    @Volatile private var names = listOf("Phone microphone", "Headset microphone")
    @Volatile private var levels = listOf(0.0, 0.0)
    @Volatile private var result: Result? = null
    private var player: AudioTrack? = null

    fun snapshot(): JSONObject {
        val captured = result
        fun input(index: Int) = JSONObject().put("name", names[index]).put("level", levels[index])
        return JSONObject().put("state", state).put("message", captured?.message ?: JSONObject.NULL)
            .put("canReplay", captured?.clips?.size == 2).put("phone", input(0)).put("headset", input(1))
    }

    @Synchronized fun start(selected: String) {
        if (busy) return
        clear()
        if (Build.VERSION.SDK_INT < 31) {
            state = "unavailable"
            result = Result("The two-microphone test needs Android 12 or later. You can still choose one microphone for visits.")
            return
        }
        val attempt = Run()
        run = attempt
        state = "starting"
        thread(name = "dual-mic-test") {
            val captured = try { sample(attempt, selected) }
            catch (_: Exception) { Result("The device did not keep two independent microphone routes. You can still record a visit with one microphone.") }
            synchronized(this) {
                levels = listOf(0.0, 0.0)
                run = null
                if (attempt.discard) {
                    state = "idle"
                } else {
                    result = captured
                    state = if (captured.clips.size == 2) "complete" else "unavailable"
                }
            }
        }
    }

    fun stop() { run?.stop = true }

    @Synchronized fun clear() {
        run?.let { it.discard = true; it.stop = true }
        player?.release()
        player = null
        result = null
        names = listOf("Phone microphone", "Headset microphone")
        levels = listOf(0.0, 0.0)
        state = "idle"
    }

    @SuppressLint("MissingPermission")
    private fun recorder(source: Int): AudioRecord = AudioRecord.Builder().setAudioSource(source)
        .setAudioFormat(AudioFormat.Builder().setSampleRate(16_000).setChannelMask(AudioFormat.CHANNEL_IN_MONO)
            .setEncoding(AudioFormat.ENCODING_PCM_16BIT).build()).setBufferSizeInBytes(32_000).build()

    private fun sample(attempt: Run, selected: String): Result {
        val inputs = microphones.options()
        val phone = inputs.firstOrNull { it.device.type == AudioDeviceInfo.TYPE_BUILTIN_MIC }
        val headsets = inputs.filter { it.headset }
        val headset = headsets.firstOrNull { it.id == selected } ?: headsets.singleOrNull()
        if (phone == null || headset == null) return Result("Connect one headset with a microphone, or select a headset in the microphone picker before testing.")
        if (microphones.busy()) return Result("The microphone is unavailable while another audio session is active.")
        var phoneRecord: AudioRecord? = null
        var headsetRecord: AudioRecord? = null
        try {
            microphones.routeHeadset(headset) { !attempt.stop }
            if (attempt.stop) return Result("Test stopped.")
            val phoneFeed = recorder(MediaRecorder.AudioSource.MIC).also { phoneRecord = it }
            val headsetFeed = recorder(MediaRecorder.AudioSource.VOICE_COMMUNICATION).also { headsetRecord = it }
            check(phoneFeed.setPreferredDevice(phone.device))
            phoneFeed.startRecording()
            headsetFeed.startRecording()
            names = listOf(microphones.name(phone.device), microphones.name(headset.device))
            return readFeeds(attempt, phone, headset, phoneFeed, headsetFeed)
        } finally {
            for (record in listOfNotNull(phoneRecord, headsetRecord)) {
                runCatching { record.stop() }
                record.release()
            }
            microphones.release()
        }
    }

    private fun readFeeds(attempt: Run, a: MicrophoneOption, b: MicrophoneOption, phone: AudioRecord, headset: AudioRecord): Result {
        val counts = intArrayOf(0, 0)
        val buffers = Array(2) { ShortArray(240_000) }
        val chunk = Array(2) { ShortArray(800) }
        val reads = intArrayOf(0, 0)
        val openUntil = SystemClock.elapsedRealtime() + 3_000
        var recordUntil = 0L
        while (!attempt.stop) {
            val time = SystemClock.elapsedRealtime()
            reads[0] = phone.read(chunk[0], 0, chunk[0].size, AudioRecord.READ_NON_BLOCKING)
            reads[1] = headset.read(chunk[1], 0, chunk[1].size, AudioRecord.READ_NON_BLOCKING)
            check(reads.all { it >= 0 })
            val inputA = phone.routedDevice
            val inputB = headset.routedDevice
            val separate = inputA?.id != inputB?.id && microphones.matches(a, inputA) && microphones.matches(b, inputB) &&
                phone.activeRecordingConfiguration?.isClientSilenced != true && headset.activeRecordingConfiguration?.isClientSilenced != true
            if (!separate || microphones.busy()) {
                if (recordUntil != 0L || time >= openUntil) return Result("Android routed the inputs together, silenced one, or changed the route. Try one microphone for visits.")
                SystemClock.sleep(15)
                continue
            }
            if (recordUntil == 0L) {
                recordUntil = time + 15_000
                state = "recording"
            }
            if (time >= recordUntil) break
            if (reads.any { it > 0 }) {
                levels = (0..1).map { channel ->
                    val count = minOf(reads[channel], buffers[channel].size - counts[channel])
                    if (count == 0) return@map levels[channel]
                    chunk[channel].copyInto(buffers[channel], counts[channel], 0, count)
                    counts[channel] += count
                    val squared = (0 until count).sumOf { index ->
                        val sample = chunk[channel][index] / 32_768.0
                        sample * sample
                    }
                    sqrt(sqrt(squared / count))
                }
            } else SystemClock.sleep(10)
        }
        val frames = minOf(counts[0], counts[1])
        if (frames < 4_000) return Result("The test was too short. Try speaking into both microphones.")
        var aEnergy = 0.0
        var bEnergy = 0.0
        var overlap = 0.0
        for (index in 0 until frames) {
            val x = buffers[0][index] / 32_768.0
            val y = buffers[1][index] / 32_768.0
            aEnergy += x * x
            bEnergy += y * y
            overlap += x * y
        }
        if (minOf(aEnergy, bEnergy) / frames < 0.000_001 || abs(overlap) / sqrt(aEnergy * bEnergy) >= 0.999) {
            return Result("One input was silent or the feeds matched. Try speaking close to each microphone.")
        }
        return Result("Replay each feed to check which microphone picked up each phrase.", buffers.indices.map { buffers[it].copyOf(counts[it]) })
    }

    @Synchronized fun replay(index: Int) {
        val clip = result?.clips?.getOrNull(index) ?: return
        player?.release()
        player = null
        val track = AudioTrack.Builder().setAudioAttributes(AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build())
            .setAudioFormat(AudioFormat.Builder().setSampleRate(16_000).setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
                .setEncoding(AudioFormat.ENCODING_PCM_16BIT).build())
            .setTransferMode(AudioTrack.MODE_STATIC).setBufferSizeInBytes(clip.size * 2).build()
        try {
            check(track.write(clip, 0, clip.size) == clip.size)
            track.play()
            player = track
        } catch (e: Exception) {
            track.release()
            throw e
        }
    }
}

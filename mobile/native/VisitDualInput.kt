package us.spillerstech.tuldmi

import android.annotation.SuppressLint
import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.AudioTimestamp
import android.media.MediaRecorder
import android.os.SystemClock
import kotlin.math.abs

/** Routes two device inputs or two receiver channels into one monotonic visit clock. */
internal class VisitDualInput(private val inputs: VisitMicrophones, private val choice: String,
                              private val pinned: List<String>) : AutoCloseable {
    private val active = mutableListOf<AudioRecord>()
    private val stereo = choice.startsWith("stereo:")
    private val selected = inputs.options()
    private lateinit var first: MicrophoneOption
    private var second: MicrophoneOption? = null
    private var left: TimedInput? = null
    private var right: TimedInput? = null
    private val interleaved = ShortArray(3_200)
    private var firstPacket = true
    var names = emptyList<String>()
        private set
    val ids get() = listOfNotNull(first.id, second?.id)

    @SuppressLint("MissingPermission")
    fun start(continueCapture: () -> Boolean) {
        if (stereo) {
            first = selected.firstOrNull { it.id == choice.removePrefix("stereo:") && inputs.isReceiver(it) }
                ?: throw MicrophoneUnavailable(true)
            val supported = first.device.channelCounts
            if (supported.isNotEmpty() && supported.none { it >= 2 }) throw monoReceiver()
            open(MediaRecorder.AudioSource.MIC, AudioFormat.CHANNEL_IN_STEREO, first)
            names = listOf("${inputs.name(first.device)} · Left", "${inputs.name(first.device)} · Right")
        } else {
            first = selected.firstOrNull { it.device.type == AudioDeviceInfo.TYPE_BUILTIN_MIC &&
                (pinned.isEmpty() || it.id == pinned.first()) }
                ?: throw MicrophoneUnavailable(detail = "The phone microphone isn’t available.")
            val headset = selected.filter { it.headset && (pinned.isEmpty() || it.id == pinned.last()) }.singleOrNull()
                ?: throw MicrophoneUnavailable(true, "Connect one supported headset microphone, or choose a single input.")
            second = headset
            inputs.routeHeadset(headset, continueCapture)
            left = TimedInput(open(MediaRecorder.AudioSource.MIC, AudioFormat.CHANNEL_IN_MONO, first))
            right = TimedInput(open(MediaRecorder.AudioSource.VOICE_COMMUNICATION, AudioFormat.CHANNEL_IN_MONO, null))
            names = listOf(inputs.name(first.device), inputs.name(headset.device))
        }
    }

    @SuppressLint("MissingPermission")
    private fun open(source: Int, channel: Int, preferred: MicrophoneOption?): AudioRecord {
        val recorder = AudioRecord.Builder().setAudioSource(source).setAudioFormat(AudioFormat.Builder()
            .setSampleRate(16_000).setChannelMask(channel).setEncoding(AudioFormat.ENCODING_PCM_16BIT).build())
            .setBufferSizeInBytes(65_536).build()
        active.add(recorder)
        if (preferred != null && !recorder.setPreferredDevice(preferred.device)) throw MicrophoneUnavailable()
        recorder.startRecording()
        if (recorder.recordingState != AudioRecord.RECORDSTATE_RECORDING) throw MicrophoneUnavailable(inputs.busy())
        return recorder
    }

    fun available(): Boolean {
        if (inputs.busy() || active.any { it.activeRecordingConfiguration?.isClientSilenced != false }) return false
        val a = active[0].routedDevice
        if (!inputs.matches(first, a)) return false
        if (stereo) {
            if ((active[0].activeRecordingConfiguration?.format?.channelCount ?: 0) < 2) throw monoReceiver()
            return true
        }
        val b = active[1].routedDevice
        return a?.id != b?.id && inputs.matches(second, b)
    }

    private fun monoReceiver() = MicrophoneUnavailable(detail = "This receiver delivers one mixed channel. Choose its single input to continue.")

    fun reconnectable() = inputs.busy() || inputs.find(first.id) == null || second?.let { inputs.find(it.id) == null } == true

    fun discardUnconfirmed() {
        if (stereo) {
            active[0].read(interleaved, 0, interleaved.size, AudioRecord.READ_NON_BLOCKING)
        } else {
            for (input in listOfNotNull(left, right)) {
                input.fill()
                input.skip(input.remaining)
            }
        }
    }

    fun read(): Pair<ShortArray, ShortArray>? {
        if (stereo) {
            val count = active[0].read(interleaved, 0, interleaved.size, AudioRecord.READ_NON_BLOCKING)
            if (count < 0) throw MicrophoneUnavailable(inputs.busy())
            val frames = count / 2
            if (frames == 0) return null
            return ShortArray(frames) { interleaved[it * 2] } to ShortArray(frames) { interleaved[it * 2 + 1] }
        }
        val a = checkNotNull(left)
        val b = checkNotNull(right)
        a.fill()
        b.fill()
        if (a.remaining == 0 || b.remaining == 0) return null
        val delta = (a.time - b.time) / TimedInput.NANOS_PER_SAMPLE
        if (abs(delta) > 4) {
            val early = if (delta < 0) a else b
            val correction = if (firstPacket) abs(delta).coerceAtMost(8_000).toInt() else 1
            early.skip(minOf(early.remaining, correction))
        }
        val count = minOf(a.remaining, b.remaining, 1_600)
        if (count <= 0) return null
        firstPacket = false
        return a.take(count) to b.take(count)
    }

    override fun close() {
        for (recorder in active) {
            runCatching { recorder.stop() }
            recorder.release()
        }
        active.clear()
        inputs.release()
    }

    private class TimedInput(private val recorder: AudioRecord) {
        companion object { const val NANOS_PER_SAMPLE = 62_500L }

        private val timestamp = AudioTimestamp()
        private val buffer = ShortArray(1_600)
        private var anchor = 0L
        private var total = 0L
        private var read = 0
        private var size = 0
        val remaining get() = size - read
        val time get() = anchor + (total - remaining) * NANOS_PER_SAMPLE

        fun fill() {
            if (remaining != 0) return
            size = recorder.read(buffer, 0, buffer.size, AudioRecord.READ_NON_BLOCKING)
            if (size < 0) throw MicrophoneUnavailable()
            read = 0
            if (size == 0) return
            val fallback = System.nanoTime() - (total + size) * NANOS_PER_SAMPLE
            val observed = if (recorder.getTimestamp(timestamp, AudioTimestamp.TIMEBASE_MONOTONIC) == AudioRecord.SUCCESS)
                timestamp.nanoTime - timestamp.framePosition * NANOS_PER_SAMPLE else fallback
            val estimate = if (abs(observed - fallback) < 800_000_000) observed else fallback
            anchor = if (total == 0L) estimate else anchor + (estimate - anchor).coerceIn(-NANOS_PER_SAMPLE, NANOS_PER_SAMPLE)
            total += size
        }

        fun skip(count: Int) { read += count }
        fun take(count: Int) = buffer.copyOfRange(read, read + count).also { skip(count) }
    }
}

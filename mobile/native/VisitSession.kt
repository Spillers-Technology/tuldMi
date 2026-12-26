package us.spillerstech.tuldmi

import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.os.SystemClock
import org.json.JSONObject
import java.util.UUID
import java.util.concurrent.Executors
import kotlin.concurrent.thread

/** Process-scoped coordinator. No Activity or WebView references. */
class VisitSession private constructor(private val context: Context) {
    companion object {
        @Volatile private var instance: VisitSession? = null

        fun get(context: Context): VisitSession = instance ?: synchronized(this) {
            instance ?: VisitSession(context.applicationContext).also { instance = it }
        }
    }

    private val preferences = context.getSharedPreferences("visit-settings", Context.MODE_PRIVATE)
    private val days get() = preferences.getInt("days", 7)
    internal val store by lazy { VisitStore(context) }
    internal val commands = VisitCommands()
    internal val elapsed get() = origin.let { if (it == 0L) 0L else SystemClock.elapsedRealtime() - it }
    @Volatile internal var origin = 0L
    @Volatile internal var token: String? = null
        private set
    @Volatile private var recordingError: String? = null
    @Volatile private var queueError: String? = null
    private val worker = Executors.newSingleThreadExecutor()
    @Volatile private var playingId: Long? = null
    private var track: AudioTrack? = null

    fun snapshot(): JSONObject = JSONObject()
        .put("state", commands.state)
        .put("elapsedMs", elapsed)
        .put("error", recordingError ?: queueError ?: JSONObject.NULL)
        .put("retentionDays", days)
        .put("playingId", playingId ?: JSONObject.NULL)
        .put("visits", store.history())

    @Synchronized fun start() {
        check(commands.state == "idle")
        stopPlayback()
        recordingError = null
        if (!VisitService.allowed(context)) {
            recordingError = "Enable the microphone and recording notifications to start."
            return
        }
        commands.start()
        token = UUID.randomUUID().toString()
        try {
            context.startForegroundService(Intent(context, VisitService::class.java)
                .setAction(VisitService.START).putExtra("token", token))
        } catch (_: Exception) {
            finish("Cannot start the microphone. Check permissions and open the app.")
        }
    }

    fun pause() = commands.pause()
    fun resume() = commands.resume()
    fun stop() = commands.stop()

    @Synchronized internal fun finish(error: String?) {
        recordingError = error
        token = null
        origin = 0L
        commands.finish()
    }

    fun transcript(visitId: Long, plain: Boolean): String = store.transcript(visitId, plain)

    @Synchronized fun delete(visitId: Long) {
        stopPlayback()
        store.delete(visitId)
    }

    @Synchronized fun retention(days: Int) {
        require(days in setOf(0, 1, 7, 30))
        stopPlayback()
        check(preferences.edit().putInt("days", days).commit())
        store.expire(days)
    }

    fun retry() {
        store.retry()
        kick()
    }

    /**
     * Queue state lives in SQLite. A worker may be killed after the foreground
     * service closes. Unlock, provisioning and new audio all drain the backlog.
     */
    fun kick() {
        worker.execute {
            try {
                android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_BACKGROUND)
                store.expire(days)
                val file = NativeSpeech.model(context)
                if (!file.isFile) return@execute
                while (true) {
                    val id = store.next() ?: break
                    try {
                        val pcm = NativeSpeech.decode(store.audio(id))
                        store.complete(id, NativeSpeech.transcribe(file.absolutePath, pcm).trim())
                    } catch (_: Exception) {
                        store.fail(id)
                    }
                }
                store.expire(days)
                queueError = null
            } catch (_: Exception) {
                queueError = "Local processing stopped. Check storage, then reopen the app."
            }
        }
    }

    @Synchronized fun replay(segmentId: Long) {
        check(commands.state == "idle")
        stopPlayback()
        val pcm = NativeSpeech.decode(store.audio(segmentId))
        require(pcm.isNotEmpty())
        val output = AudioTrack.Builder()
            .setAudioAttributes(AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build())
            .setAudioFormat(AudioFormat.Builder()
                .setSampleRate(16_000)
                .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                .setChannelMask(AudioFormat.CHANNEL_OUT_MONO).build())
            .setTransferMode(AudioTrack.MODE_STATIC)
            .setBufferSizeInBytes(pcm.size * 2)
            .build()
        try {
            check(output.write(pcm, 0, pcm.size) == pcm.size)
            output.play()
            track = output
            playingId = segmentId
            val count = pcm.size
            val deadline = SystemClock.elapsedRealtime() + count / 16 + 1_000
            thread(name = "visit-playback") {
                while (true) {
                    Thread.sleep(100)
                    synchronized(this) {
                        if (track !== output) return@thread
                        if (SystemClock.elapsedRealtime() >= deadline ||
                            output.playbackHeadPosition >= count ||
                            output.playState != AudioTrack.PLAYSTATE_PLAYING) {
                            stopPlayback()
                            return@thread
                        }
                    }
                }
            }
        } catch (e: Exception) {
            track = null
            playingId = null
            output.release()
            throw e
        }
    }

    @Synchronized fun stopPlayback() {
        val output = track ?: return
        track = null
        playingId = null
        output.release()
    }
}

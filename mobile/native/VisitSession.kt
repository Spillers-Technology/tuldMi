package us.spillerstech.tuldmi

import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.BatteryManager
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.os.SystemClock
import android.os.Build
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicInteger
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
    internal val elapsed get() = origin.let { if (it == 0L) 0L else recoveredMs + SystemClock.elapsedRealtime() - it }
    @Volatile private var recoveredMs = 0L
    private var recoveryChecked = false
    @Volatile internal var recovered: Triple<Long, Long, Long>? = null
        private set
    @Volatile internal var origin = 0L
    @Volatile internal var token: String? = null
        private set
    @Volatile private var recordingError: String? = null
    @Volatile private var queueError: String? = null
    private val worker = Executors.newSingleThreadExecutor()
    private val wake = AtomicInteger()
    @Volatile private var upgradeRunning: Long? = null
    private val upgradesPaused get() = preferences.getBoolean("upgradesPaused", false)
    internal val autoResume get() = preferences.getBoolean("autoResumeVisit", true)
    internal val microphones = VisitMicrophones(context)
    internal val dualMicProbe = DualMicProbe(context)
    internal val selectedMic get() = preferences.getString("visitMicrophone", "system") ?: "system"
    @Volatile internal var activeMicName: String? = null
    @Volatile internal var inputLabels: List<String> = emptyList()
        private set
    @Volatile internal var activeVisitId: Long? = null
    @Volatile internal var liveInputs = JSONArray()
    @Volatile private var playingId: Long? = null
    @Volatile private var playingVisitId: Long? = null
    private val playbackQueue = ArrayDeque<Long>()
    private var track: AudioTrack? = null

    fun snapshot(): JSONObject = JSONObject()
        .put("state", commands.state)
        .put("elapsedMs", elapsed)
        .put("autoResume", autoResume)
        .put("microphones", microphones.snapshot(selectedMic, activeMicName).put("both", Build.VERSION.SDK_INT >= 31)
            .put("live", liveInputs))
        .put("micTest", dualMicProbe.snapshot())
        .put("error", recordingError ?: queueError ?: JSONObject.NULL)
        .put("retentionDays", days)
        .put("playingId", playingId ?: JSONObject.NULL)
        .put("playingVisitId", playingVisitId ?: JSONObject.NULL)
        .put("upgrades", JSONObject().put("paused", upgradesPaused).put("charging", onPower())
            .put("jobs", store.upgradeSnapshot(upgradeRunning)))
        .put("visits", store.history())

    @Synchronized fun recover() {
        if (recoveryChecked) return
        val saved = store.recoverOpen()
        scheduleUpgrades()
        recoveryChecked = true
        if (saved == null) return
        restorePaused(saved)
    }

    private fun restorePaused(saved: Triple<Long, Long, Long>) {
        recovered = saved
        activeVisitId = saved.first
        recoveredMs = maxOf(saved.third, System.currentTimeMillis()) - saved.second
        origin = SystemClock.elapsedRealtime()
        commands.recover()
        recordingError = "Visit recovered. Resume recording when you’re ready."
    }

    @Synchronized fun start(autoResume: Boolean, labels: List<String>) {
        check(commands.state == "idle")
        check(!dualMicProbe.busy)
        dualMicProbe.clear()
        setAutoResume(autoResume)
        inputLabels = labels
        stopPlayback()
        recordingError = null
        if (!VisitService.allowed(context)) {
            recordingError = "Enable the microphone and recording notifications to start."
            return
        }
        commands.start()
        launch()
    }

    private fun launch() {
        token = UUID.randomUUID().toString()
        try {
            context.startForegroundService(Intent(context, VisitService::class.java)
                .setAction(VisitService.START).putExtra("token", token))
        } catch (_: Exception) {
            serviceStartFailed()
        }
    }

    @Synchronized internal fun serviceStartFailed() {
        token = null
        if (recovered != null && !commands.stopRequested) {
            commands.interrupted()
            recordingError = "The microphone is unavailable. Try resuming again."
        } else {
            finish("Cannot start the microphone. Check permissions and open the app.")
        }
    }

    @Synchronized internal fun serviceInterrupted() {
        val saved = runCatching { store.recoverOpen() }
        finish(null)
        saved.getOrNull()?.let { restorePaused(it) }
        if (saved.isFailure) recordingError = "Reopen tuldMi to recover this visit."
    }

    fun pause() = commands.pause()
    @Synchronized fun resume() {
        if (commands.state != "paused") return
        if (!VisitService.allowed(context)) {
            recordingError = "Enable the microphone and recording notifications before resuming."
            return
        }
        commands.resume()
        recordingError = null
        if (token == null && recovered != null) launch()
    }

    @Synchronized fun stop() {
        val saved = recovered
        if (token == null && saved != null) {
            store.update(saved.first, saved.third, end = true, interrupted = true)
            finish(null)
        } else commands.stop()
    }

    internal fun setAutoResume(enabled: Boolean) {
        check(preferences.edit().putBoolean("autoResumeVisit", enabled).commit())
        if (!enabled) commands.disableAutomaticResume()
    }

    internal fun selectMic(id: String) {
        if (commands.state != "idle" && commands.state != "paused") return
        if (id == "system" || id == "both" && Build.VERSION.SDK_INT >= 31 || microphones.find(id.removePrefix("stereo:")) != null) {
            activeVisitId?.let { store.pinInputs(it, emptyList()) }
            check(preferences.edit().putString("visitMicrophone", id).commit())
            commands.disableAutomaticResume()
        }
    }

    internal fun selectedMicAvailable(): Boolean = when (val selected = selectedMic) {
        "system" -> true
        "both" -> activeVisitId?.let { visit ->
            val pinned = store.pinnedInputs(visit)
            if (pinned.isEmpty()) microphones.options().count { it.headset } == 1
            else pinned.all { microphones.find(it) != null }
        } ?: false
        else -> microphones.find(selected.removePrefix("stereo:")) != null
    }

    internal fun resumedFromInterruption() { recordingError = null }

    internal fun interruption(message: String, autoResumeEligible: Boolean) {
        recordingError = message
        commands.interrupted(autoResumeEligible && autoResume)
        kick()
    }

    @Synchronized internal fun finish(error: String?) {
        recordingError = error
        token = null
        origin = 0L
        recoveredMs = 0L
        recovered = null
        activeVisitId = null
        commands.finish()
        kick()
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

    internal fun queueUpgrade(visit: Long, model: PhoneModel, chargingOnly: Boolean) {
        check(NativeSpeech.model(context, model).isFile)
        store.queueUpgrade(visit, model, chargingOnly)
        scheduleUpgrades()
        kick()
    }

    internal fun editUpgrade(visit: Long, retry: Boolean) {
        store.editUpgrade(visit, retry)
        scheduleUpgrades()
        kick()
    }

    internal fun pauseUpgrades(paused: Boolean) {
        check(preferences.edit().putBoolean("upgradesPaused", paused).commit())
        scheduleUpgrades()
        kick()
    }

    private fun scheduleUpgrades() = UpgradeJob.schedule(context, !upgradesPaused && store.hasUpgrades())

    private fun onPower(): Boolean = (context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        ?.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) ?: 0) != 0

    /**
     * Queue state lives in SQLite. A worker may be killed after the foreground
     * service closes. Unlock, provisioning and new audio all drain the backlog.
     */
    fun kick() {
        if (wake.getAndIncrement() != 0) return
        worker.execute {
            android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_BACKGROUND)
            do {
                val signals = wake.get()
                try {
                    store.expire(days)
                    val file = NativeSpeech.model(context)
                    while (true) {
                        val id = if (file.isFile) store.next() else null
                        if (id != null) {
                            try {
                                val pcm = NativeSpeech.decode(store.audio(id))
                                store.complete(id, NativeSpeech.transcribe(file.absolutePath, pcm).trim())
                            } catch (_: Exception) {
                                store.fail(id)
                            }
                            continue
                        }
                        if (!upgradeNext()) break
                    }
                    store.expire(days)
                    queueError = null
                } catch (_: Exception) {
                    queueError = "Local processing stopped. Check storage, then reopen the app."
                } finally {
                    upgradeRunning = null
                }
            } while (wake.addAndGet(-signals) != 0)
        }
    }

    internal fun runScheduled(active: () -> Boolean, completed: (Boolean) -> Unit) {
        worker.execute {
            val retry = try {
                android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_BACKGROUND)
                while (active() && onPower() && upgradeNext()) { /* Check constraints between clips. */ }
                !upgradesPaused && store.hasUpgrades()
            } catch (_: Exception) {
                true
            }
            completed(retry)
        }
    }

    private fun upgradeNext(): Boolean {
        if (upgradesPaused || dualMicProbe.busy || commands.state != "idle" && commands.state != "paused") return false
        val clip = store.nextUpgrade(onPower()) ?: return false
        if (!store.beganUpgrade(clip)) return true
        upgradeRunning = clip.job
        val start = SystemClock.elapsedRealtime()
        try {
            val text = try {
                val pcm = NativeSpeech.decode(store.audio(clip.segment))
                NativeSpeech.transcribe(NativeSpeech.model(context, clip.model).absolutePath, pcm).trim()
            } catch (_: Exception) { null }
            store.saveUpgrade(clip, text, SystemClock.elapsedRealtime() - start)
        } finally {
            upgradeRunning = null
        }
        return true
    }

    @Synchronized fun replay(segmentId: Long) {
        check(commands.state == "idle")
        stopPlayback()
        playClip(segmentId)
    }

    @Synchronized fun replayVisit(visit: Long) {
        check(commands.state == "idle")
        stopPlayback()
        playbackQueue.addAll(store.playbackClips(visit))
        val first = playbackQueue.removeFirstOrNull() ?: return
        playingVisitId = visit
        try { playClip(first) } catch (e: Exception) { stopPlayback(); throw e }
    }

    private fun playClip(segmentId: Long) {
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
                            releasePlayback()
                            val next = playbackQueue.removeFirstOrNull()
                            if (next == null) stopPlayback()
                            else try { playClip(next) } catch (_: Exception) {
                                stopPlayback()
                                recordingError = "Couldn’t play the rest of this visit."
                            }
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
        playingVisitId = null
        playbackQueue.clear()
        releasePlayback()
    }

    private fun releasePlayback() {
        val output = track ?: return
        track = null
        playingId = null
        output.release()
    }
}

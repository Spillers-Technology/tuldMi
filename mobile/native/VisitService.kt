package us.spillerstech.tuldmi

import android.Manifest
import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.AudioRouting
import android.media.MediaRecorder
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread
import kotlin.math.sqrt
import org.json.JSONArray
import org.json.JSONObject

/** Explicit user start only. Never restart capture after process loss. */
class VisitService : Service() {
    companion object {
        internal const val START = "start"
        private const val CHANNEL = "active-visit"
        private const val NOTIFICATION = 409
        private const val STORAGE_RESERVE = 16L * 1024 * 1024

        internal fun allowed(context: Context): Boolean {
            if (context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) !=
                PackageManager.PERMISSION_GRANTED) return false
            val manager = checkNotNull(context.getSystemService(NotificationManager::class.java))
            if (!manager.areNotificationsEnabled()) return false
            if (manager.getNotificationChannel(CHANNEL) == null) {
                manager.createNotificationChannel(NotificationChannel(
                    CHANNEL, "Recording controls", NotificationManager.IMPORTANCE_LOW,
                ))
            }
            return (manager.getNotificationChannel(CHANNEL)?.importance ?: NotificationManager.IMPORTANCE_NONE) >
                NotificationManager.IMPORTANCE_NONE
        }
    }

    private val session by lazy { VisitSession.get(this) }
    private val commands get() = session.commands
    private var running = false
    @Volatile private var destroyed = false

    override fun onBind(intent: Intent?) = null

    private fun notification(): Notification {
        val token = checkNotNull(session.token)
        fun control(name: String): PendingIntent {
            val control = Intent(this, VisitService::class.java).setAction(name).putExtra("token", token)
            return PendingIntent.getService(this, token.hashCode(), control,
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        }
        val state = commands.state
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP), PendingIntent.FLAG_IMMUTABLE)
        val builder = Notification.Builder(this, CHANNEL)
            .setSmallIcon(android.R.drawable.ic_btn_speak_now)
            .setContentTitle(when (state) {
                "recording" -> "tuldMi • Recording microphone"
                "paused" -> "tuldMi • Paused"
                "stopping" -> "tuldMi • Finishing visit"
                else -> "tuldMi • Starting microphone"
            })
            .setOngoing(true)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setOnlyAlertOnce(true)
            .setContentIntent(open)
            // Android 14+ permits swiping away some ongoing notifications.
            // Never intentionally continue a hidden recording.
            .setContentText("Dismissing this notification stops the visit.")
            .setDeleteIntent(control("stop"))
            .setCategory(Notification.CATEGORY_SERVICE)
            .setWhen(System.currentTimeMillis() - session.elapsed)
            .setUsesChronometer(session.origin != 0L)
        if (android.os.Build.VERSION.SDK_INT >= 31) {
            builder.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
        }
        if (state == "recording") {
            builder.addAction(Notification.Action.Builder(null, "Pause", control("pause")).build())
        }
        builder.addAction(Notification.Action.Builder(null, "Stop", control("stop")).build())
        return builder.build()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val token = session.token
        if (token == null || intent == null || intent.getStringExtra("token") != token) {
            if (!running) stopSelf(startId)
            return START_NOT_STICKY
        }
        when (intent.action) {
            "stop" -> commands.stop()
            "pause" -> commands.pause()
            START -> if (!running) {
                try {
                    visit = session.recovered?.first ?: 0L
                    start = session.recovered?.second ?: 0L
                    lastHeartbeat = 0L
                    startForeground(NOTIFICATION, notification())
                    running = true
                    thread(name = "visit-record") { capture() }
                } catch (_: Exception) {
                    running = false
                    session.serviceStartFailed()
                    stopSelf()
                }
            }
        }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        destroyed = true
        if (running) commands.stop()
        super.onDestroy()
    }

    private fun notifyState() {
        checkNotNull(getSystemService(NotificationManager::class.java)).notify(NOTIFICATION, notification())
    }

    private class InterruptedVisit(val reason: String) : Exception()
    private val microphones get() = session.microphones

    private fun checkInput(recorder: AudioRecord? = null) {
        if (!allowed(this)) throw InterruptedVisit("Microphone or recording notifications disabled.")
        if (noBackupFilesDir.usableSpace < STORAGE_RESERVE) {
            throw InterruptedVisit("Low storage. Free space before starting another visit.")
        }
        val unavailable = microphones.busy()
        if (unavailable || recorder?.activeRecordingConfiguration?.isClientSilenced == true) {
            throw MicrophoneUnavailable(unavailable)
        }
    }

    private var visit = 0L
    private var start = 0L
    private var lastHeartbeat = 0L
    private var lastSave = 0L

    private fun heartbeat(recorder: AudioRecord?) {
        val now = SystemClock.elapsedRealtime()
        if (now - lastHeartbeat < 1000) return
        checkInput(recorder)
        if (visit != 0L && now - lastSave >= 5_000) {
            session.store.update(visit, start + session.elapsed)
            lastSave = now
        }
        lastHeartbeat = now
    }

    private fun capture() {
        var failure: String? = null
        try {
            // Initialize encrypted storage before acquiring the microphone.
            session.store
            while (!commands.stopRequested) {
                if (commands.pauseRequested) {
                    commands.paused()
                    notifyState()
                    while (commands.pauseRequested && !commands.stopRequested) {
                        if (commands.isWaitingToResume() && !microphones.busy() && allowed(this) &&
                            session.selectedMicAvailable() &&
                            commands.resumeIfReady(session.autoResume, microphoneReady = true)) {
                            session.resumedFromInterruption()
                            break
                        }
                        SystemClock.sleep(100)
                    }
                    if (!commands.stopRequested) notifyState()
                } else {
                    try {
                        recordUntilPause()
                    } catch (e: MicrophoneUnavailable) {
                        if (visit == 0L) throw InterruptedVisit("The microphone is unavailable. Try starting again.")
                        session.store.update(visit, start + session.elapsed)
                        val message = e.detail ?: if (session.selectedMic == "system") "The microphone is unavailable. This visit is paused."
                            else "The selected microphone is unavailable. Reconnect it or choose another microphone."
                        session.interruption(message, e.autoResumeEligible)
                    }
                }
            }
        } catch (e: InterruptedVisit) {
            failure = e.reason
        } catch (_: Exception) {
            failure = "Visit interrupted. Check microphone access and local storage. Recent speech may be missing."
        } finally {
            commands.stop()
            if (destroyed) failure = "Recording interrupted by the system."
            if (visit != 0L) {
                try {
                    session.store.update(visit, start + session.elapsed, end = !destroyed, interrupted = failure != null)
                } catch (_: Exception) {
                    failure = "Could not finalize visit. Check storage and reopen the app."
                }
            }
            Handler(Looper.getMainLooper()).post {
                running = false
                stopForeground(STOP_FOREGROUND_REMOVE)
                stopSelf()
                if (destroyed) session.serviceInterrupted() else session.finish(failure)
            }
        }
    }

    @SuppressLint("MissingPermission", "WakelockTimeout")
    private fun recordUntilPause() {
        checkInput()
        val power = checkNotNull(getSystemService(PowerManager::class.java))
        val wake = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "tuldMi:visit")
        wake.acquire()
        try {
            val choice = session.selectedMic
            if (choice == "both" || choice.startsWith("stereo:")) {
                recordDual(choice)
                return
            }
            val input = if (choice == "system") null else microphones.find(choice) ?: throw MicrophoneUnavailable(true)
            if (input?.headset == true) microphones.routeHeadset(input) { !commands.stopRequested }
            NativeSpeech.beginCapture(this)
            if (commands.stopRequested) return
            val sampleRate = if (input?.headset == true && Build.VERSION.SDK_INT < 31) 8_000 else 16_000
            val channel = AudioFormat.CHANNEL_IN_MONO
            val encoding = AudioFormat.ENCODING_PCM_16BIT
            val min = AudioRecord.getMinBufferSize(sampleRate, channel, encoding)
            check(min > 0)
            val source = if (input?.headset == true) MediaRecorder.AudioSource.VOICE_COMMUNICATION else MediaRecorder.AudioSource.MIC
            val recorder = AudioRecord(source, sampleRate, channel, encoding,
                maxOf(min * 2, 128_000))
            try {
                if (recorder.state != AudioRecord.STATE_INITIALIZED) throw MicrophoneUnavailable(microphones.busy())
                if (input != null && !input.headset && !recorder.setPreferredDevice(input.device)) throw MicrophoneUnavailable()
                try {
                    recorder.startRecording()
                } catch (_: IllegalStateException) {
                    throw MicrophoneUnavailable(microphones.busy())
                }
                if (recorder.recordingState != AudioRecord.RECORDSTATE_RECORDING) throw MicrophoneUnavailable(microphones.busy())
                if (input != null) awaitInput(recorder, input)
                if (commands.stopRequested) return
                val base = session.elapsed
                if (visit == 0L) {
                    start = System.currentTimeMillis()
                    session.origin = SystemClock.elapsedRealtime()
                    visit = session.store.begin(start, session.inputLabels)
                    session.activeVisitId = visit
                }
                try {
                    read(recorder, base, sampleRate, input)
                } finally {
                    // Close the mic before draining the final speech window.
                    runCatching { recorder.stop() }
                    persist(base, shortArrayOf(), true)
                }
            } finally {
                recorder.release()
            }
        } finally {
            session.activeMicName = null
            session.liveInputs = JSONArray()
            try { microphones.release() } finally { wake.release() }
        }
    }

    private fun recordDual(choice: String) {
        if (visit == 0L) {
            start = System.currentTimeMillis()
            session.origin = SystemClock.elapsedRealtime()
            visit = session.store.begin(start, session.inputLabels)
            session.activeVisitId = visit
        }
        VisitDualInput(microphones, choice, session.store.pinnedInputs(visit)).use { stream ->
            stream.start { !commands.stopRequested }
            val deadline = SystemClock.elapsedRealtime() + 3_000
            while (!commands.stopRequested && !stream.available()) {
                if (SystemClock.elapsedRealtime() >= deadline) throw MicrophoneUnavailable(stream.reconnectable(),
                    "Both microphones couldn’t stay available. Reconnect them or choose one microphone.")
                stream.discardUnconfirmed()
                SystemClock.sleep(20)
            }
            if (commands.stopRequested) return
            session.store.pinInputs(visit, stream.ids)
            NativeSpeech.beginCapture(this, dual = true)
            val base = session.elapsed
            var samples = 0L
            var last = SystemClock.elapsedRealtime()
            var lastMeter = 0L
            var identicalFrames = 0
            try {
                while (!commands.stopRequested && !commands.pauseRequested) {
                    val now = SystemClock.elapsedRealtime()
                    if (!stream.available()) throw MicrophoneUnavailable(stream.reconnectable(),
                        "A microphone disconnected or became unavailable. This visit is paused.")
                    val pair = stream.read()
                    if (pair == null) {
                        if (now - last > 3_000) throw MicrophoneUnavailable(stream.reconnectable())
                        SystemClock.sleep(10)
                        continue
                    }
                    last = now
                    if (samples == 0L) { commands.recording(); notifyState() }
                    samples += pair.first.size
                    if (session.elapsed - base - samples / 16 > 3_000) {
                        throw MicrophoneUnavailable(detail = "Microphone processing fell behind. This visit is paused.")
                    }
                    if (now - lastMeter > 180) {
                        val signal = pair.first.indices.sumOf { index ->
                            val a = pair.first[index] / 32_768.0
                            val b = pair.second[index] / 32_768.0
                            a * a + b * b
                        }
                        if (signal > pair.first.size * 0.000_01) {
                            val difference = pair.first.indices.sumOf { index ->
                                val delta = (pair.first[index] - pair.second[index]) / 32_768.0
                                delta * delta
                            }
                            identicalFrames = if (difference < signal * 0.000_05) identicalFrames + pair.first.size else 0
                        }
                        val duplicate = identicalFrames >= 4_800
                        if (duplicate && choice == "both") throw MicrophoneUnavailable(detail =
                            "Both requested microphones are delivering the same feed. Choose one input or reconnect the headset.")
                        session.liveInputs = JSONArray().apply {
                            for ((index, channel) in listOf(pair.first, pair.second).withIndex()) {
                                if (duplicate && index == 1) break
                                val rms = sqrt(channel.sumOf { val value = it / 32_768.0; value * value } / channel.size)
                                put(JSONObject().put("name", if (duplicate) "Receiver · mixed feed" else stream.names[index]).put("level", sqrt(rms))
                                    .put("label", session.inputLabels.getOrNull(index) ?: ""))
                            }
                        }
                        lastMeter = now
                    }
                    heartbeat(null)
                    saveDual(base, pair.first, pair.second)
                }
            } finally {
                saveDual(base, shortArrayOf(), shortArrayOf(), true)
            }
        }
    }

    private fun saveDual(base: Long, first: ShortArray, second: ShortArray, flush: Boolean = false) {
        for (clip in NativeSpeech.pushDual(first, second, flush)) {
            session.store.append(visit, base + clip.offsetMs, clip.durationMs, clip.mix, clip.stems)
            session.kick()
        }
    }

    private fun awaitInput(recorder: AudioRecord, input: MicrophoneOption) {
        val probe = ShortArray(320)
        val until = SystemClock.elapsedRealtime() + 2_000
        while (!commands.stopRequested && !microphones.matches(input, recorder.routedDevice)) {
            checkInput(recorder)
            if (SystemClock.elapsedRealtime() >= until) throw MicrophoneUnavailable(microphones.find(input.id) == null)
            recorder.read(probe, 0, probe.size, AudioRecord.READ_NON_BLOCKING)
            SystemClock.sleep(30)
        }
    }

    private fun read(recorder: AudioRecord, base: Long, rate: Int, input: MicrophoneOption?) {
        val pcm = ShortArray(rate / 10)
        var samples = 0L
        var last = SystemClock.elapsedRealtime()
        var previous = 0
        val routeChanged = AtomicBoolean(true)
        val observer = AudioRouting.OnRoutingChangedListener { routeChanged.set(true) }
        recorder.addOnRoutingChangedListener(observer, Handler(Looper.getMainLooper()))
        try {
            while (!commands.stopRequested && !commands.pauseRequested) {
                val count = recorder.read(pcm, 0, pcm.size, AudioRecord.READ_NON_BLOCKING)
                val now = SystemClock.elapsedRealtime()
                if (count < 0 || now - last > 3_000) throw MicrophoneUnavailable(microphones.busy())
                if (count == 0) {
                    SystemClock.sleep(10)
                    continue
                }
                last = now
                if (routeChanged.getAndSet(false) || now - lastHeartbeat >= 1_000) {
                    val actual = recorder.routedDevice
                    if (input != null && !microphones.matches(input, actual)) {
                        throw MicrophoneUnavailable(microphones.busy() || microphones.find(input.id) == null)
                    }
                    session.activeMicName = actual?.let(microphones::name)
                }
                if (samples == 0L) {
                    checkInput(recorder)
                    commands.recording()
                    notifyState()
                }
                samples += count
                if (session.elapsed - base - samples * 1_000 / rate > 3_000) {
                    throw InterruptedVisit("Audio processing fell behind. The visit was interrupted.")
                }
                heartbeat(recorder)
                if (rate == 16_000) {
                    persist(base, if (count == pcm.size) pcm else pcm.copyOf(count), false)
                } else {
                    val resampled = ShortArray(count * 2)
                    for (index in 0 until count) {
                        val sample = pcm[index].toInt()
                        resampled[index * 2] = ((previous + sample) / 2).toShort()
                        resampled[index * 2 + 1] = sample.toShort()
                        previous = sample
                    }
                    persist(base, resampled, false)
                }
            }
        } finally { recorder.removeOnRoutingChangedListener(observer) }
    }

    private fun persist(base: Long, pcm: ShortArray, flush: Boolean) {
        for (clip in NativeSpeech.push(pcm, flush)) {
            if (clip.pcm.isEmpty()) continue
            val bytes = NativeSpeech.encode(clip.pcm)
            check(bytes.isNotEmpty())
            session.store.append(visit, base + clip.offsetMs, clip.pcm.size.toLong() / 16, bytes)
            session.kick()
        }
    }
}

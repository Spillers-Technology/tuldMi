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
import android.media.AudioManager
import android.media.AudioRecord
import android.media.MediaRecorder
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import kotlin.concurrent.thread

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
    private class MicrophoneUnavailable(val autoResumeEligible: Boolean) : Exception()

    private val audioManager by lazy { checkNotNull(getSystemService(AudioManager::class.java)) }

    private fun microphoneInUse(): Boolean = audioManager.isMicrophoneMute || when (audioManager.mode) {
        AudioManager.MODE_IN_CALL, AudioManager.MODE_IN_COMMUNICATION, AudioManager.MODE_RINGTONE -> true
        else -> false
    }

    private fun checkInput(recorder: AudioRecord? = null) {
        if (!allowed(this)) throw InterruptedVisit("Microphone or recording notifications disabled.")
        if (noBackupFilesDir.usableSpace < STORAGE_RESERVE) {
            throw InterruptedVisit("Low storage. Free space before starting another visit.")
        }
        val unavailable = microphoneInUse()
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
                        if (commands.resumeIfReady(session.autoResume, !microphoneInUse() && allowed(this))) {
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
                        session.interruption("The microphone is unavailable. This visit is paused.", e.autoResumeEligible)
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
            NativeSpeech.beginCapture(this)
            if (commands.stopRequested) return
            val channel = AudioFormat.CHANNEL_IN_MONO
            val encoding = AudioFormat.ENCODING_PCM_16BIT
            val min = AudioRecord.getMinBufferSize(16_000, channel, encoding)
            check(min > 0)
            val recorder = AudioRecord(MediaRecorder.AudioSource.MIC, 16_000, channel, encoding,
                maxOf(min * 2, 128_000))
            try {
                if (recorder.state != AudioRecord.STATE_INITIALIZED) throw MicrophoneUnavailable(microphoneInUse())
                try {
                    recorder.startRecording()
                } catch (_: IllegalStateException) {
                    throw MicrophoneUnavailable(microphoneInUse())
                }
                if (recorder.recordingState != AudioRecord.RECORDSTATE_RECORDING) throw MicrophoneUnavailable(microphoneInUse())
                val base = session.elapsed
                if (visit == 0L) {
                    start = System.currentTimeMillis()
                    session.origin = SystemClock.elapsedRealtime()
                    visit = session.store.begin(start)
                }
                try {
                    read(recorder, base)
                } finally {
                    // Close the mic before draining the final speech window.
                    runCatching { recorder.stop() }
                    persist(base, shortArrayOf(), true)
                }
            } finally {
                recorder.release()
            }
        } finally {
            wake.release()
        }
    }

    private fun read(recorder: AudioRecord, base: Long) {
        val pcm = ShortArray(1_600)
        var samples = 0L
        var last = SystemClock.elapsedRealtime()
        while (!commands.stopRequested && !commands.pauseRequested) {
            val count = recorder.read(pcm, 0, pcm.size, AudioRecord.READ_NON_BLOCKING)
            val now = SystemClock.elapsedRealtime()
            if (count < 0 || now - last > 3_000) throw MicrophoneUnavailable(microphoneInUse())
            if (count == 0) {
                SystemClock.sleep(10)
                continue
            }
            last = now
            if (samples == 0L) {
                checkInput(recorder)
                commands.recording()
                notifyState()
            }
            samples += count
            if (session.elapsed - base - samples / 16 > 3_000) {
                throw InterruptedVisit("Audio processing fell behind. The visit was interrupted.")
            }
            heartbeat(recorder)
            persist(base, if (count == pcm.size) pcm else pcm.copyOf(count), false)
        }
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

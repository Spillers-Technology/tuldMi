package us.spillerstech.tuldmi

/** UI/notification requests are distinct from confirmed microphone state. */
internal class VisitCommands {
    @Volatile var state = "idle"
        private set
    @Volatile var stopRequested = false
        private set
    @Volatile var pauseRequested = false
        private set
    private var awaitingMicrophone = false

    @Synchronized fun start() {
        check(state == "idle")
        stopRequested = false
        pauseRequested = false
        awaitingMicrophone = false
        state = "starting"
    }

    @Synchronized fun recording() {
        if (state == "starting") state = "recording"
    }

    @Synchronized fun pause() {
        if (state == "recording") pauseRequested = true
    }

    @Synchronized fun paused() {
        if (state == "recording" && pauseRequested) state = "paused"
    }

    @Synchronized fun interrupted(autoResumeEligible: Boolean = false) {
        if (stopRequested) return
        pauseRequested = true
        awaitingMicrophone = autoResumeEligible
        state = "paused"
    }

    @Synchronized fun disableAutomaticResume() { awaitingMicrophone = false }

    @Synchronized fun isWaitingToResume() = awaitingMicrophone && state == "paused"

    @Synchronized fun recover() {
        stopRequested = false
        interrupted()
    }

    @Synchronized fun resumeIfReady(enabled: Boolean, microphoneReady: Boolean): Boolean {
        if (!enabled || !microphoneReady || !awaitingMicrophone || state != "paused") return false
        resume()
        return true
    }

    @Synchronized fun resume() {
        if (state != "paused") return
        pauseRequested = false
        awaitingMicrophone = false
        state = "starting"
    }

    @Synchronized fun stop() {
        if (state == "idle") return
        stopRequested = true
        state = "stopping"
    }

    @Synchronized fun finish() {
        state = "idle"
    }
}

internal fun visitTranscript(lines: List<Pair<Long, String>>, plain: Boolean): String =
    lines.filter { it.second.isNotBlank() }.joinToString("\n") { (offset, text) ->
        val secs = offset / 1000
        if (plain) text else String.format(
            java.util.Locale.ROOT, "[%02d:%02d:%02d] Unknown speaker: %s",
            secs / 3600, secs / 60 % 60, secs % 60, text,
        )
    }

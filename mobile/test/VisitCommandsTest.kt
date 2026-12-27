package us.spillerstech.tuldmi

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class VisitCommandsTest {
    @Test fun startsAndPausesOnlyAfterDeviceAcknowledgement() {
        val state = VisitCommands()
        assertEquals("idle", state.state)
        state.start()
        assertEquals("starting", state.state)
        state.recording()
        state.pause()
        assertEquals("recording", state.state)
        assertTrue(state.pauseRequested)
        state.paused()
        assertEquals("paused", state.state)
        state.resume()
        assertFalse(state.pauseRequested)
        assertEquals("starting", state.state)
        state.recording()
        assertEquals("recording", state.state)
    }

    @Test fun stopWinsAgainstLateCallbacksAndResume() {
        for (acknowledged in listOf(false, true)) {
            val state = VisitCommands()
            state.start()
            if (acknowledged) {
                state.recording()
                state.pause()
            }
            state.stop()
            state.recording()
            state.paused()
            state.resume()
            assertTrue(state.stopRequested)
            assertEquals("stopping", state.state)
            state.finish()
            state.resume()
            assertEquals("idle", state.state)
            state.start()
            assertFalse(state.pauseRequested)
            assertFalse(state.stopRequested)
        }
    }

    @Test fun automaticResumeRequiresASystemInterruptionAndCurrentConsent() {
        val state = VisitCommands()
        state.start()
        state.recording()
        state.interrupted(autoResumeEligible = true)
        assertFalse(state.resumeIfReady(enabled = true, microphoneReady = false))
        assertTrue(state.resumeIfReady(enabled = true, microphoneReady = true))
        assertEquals("starting", state.state)
        assertFalse(state.resumeIfReady(enabled = true, microphoneReady = true))
        state.recording()
        state.interrupted(autoResumeEligible = true)
        state.disableAutomaticResume()
        assertFalse(state.resumeIfReady(enabled = true, microphoneReady = true))
        state.resume()
        state.stop()
        state.recover()
        assertEquals("paused", state.state)
        assertFalse(state.resumeIfReady(enabled = true, microphoneReady = true))
    }

    @Test(expected = IllegalStateException::class)
    fun rejectsOverlappingVisits() {
        val state = VisitCommands()
        state.start()
        state.start()
    }

    @Test fun copyUsesElapsedTimeAndDoesNotGuessSpeakers() {
        val rows = listOf(0L to "Hello", 10L to " ", 3_723_990L to "Goodbye")
        assertEquals("[00:00:00] Unknown speaker: Hello\n[01:02:03] Unknown speaker: Goodbye",
            visitTranscript(rows, false))
        assertEquals("Hello\nGoodbye", visitTranscript(rows, true))
    }
}

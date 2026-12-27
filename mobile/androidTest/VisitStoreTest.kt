package us.spillerstech.tuldmi

import android.content.Context
import android.content.ContextWrapper
import android.content.pm.PackageManager
import android.util.Base64
import android.database.sqlite.SQLiteDatabase
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.RGBLuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import com.google.zxing.qrcode.QRCodeWriter
import org.json.JSONObject
import org.junit.After
import org.junit.Assume.assumeTrue
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.security.KeyStore
import java.util.UUID

@RunWith(AndroidJUnit4::class)
class VisitStoreTest {
    private val target = InstrumentationRegistry.getInstrumentation().targetContext
    private val alias = "visit-test-${UUID.randomUUID()}"
    private val folder = File(target.noBackupFilesDir, alias)
    private val sandbox = object : ContextWrapper(target) {
        override fun getNoBackupFilesDir(): File = folder
    }
    private lateinit var store: VisitStore
    private val old = System.currentTimeMillis() - 3L * 86_400_000
    private val speech = "Synthetic-visit-text-1234"
    private val audio = "Synthetic-visit-opus-5678".toByteArray()

    @Before fun create() {
        check(folder.mkdir())
        store = VisitStore(sandbox, alias)
    }

    @After fun cleanup() {
        if (::store.isInitialized) store.close()
        KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.deleteEntry(alias)
        folder.deleteRecursively()
    }

    private fun reopen() {
        store.close()
        store = VisitStore(sandbox, alias)
    }

    private fun rawDb() = SQLiteDatabase.openDatabase(File(folder, "visits.db").path, null,
        SQLiteDatabase.OPEN_READWRITE)

    @Test fun deniedMicrophoneCannotStartRecording() {
        val denied = object : ContextWrapper(target) {
            override fun checkSelfPermission(permission: String): Int = PackageManager.PERMISSION_DENIED
        }
        assertFalse(VisitService.allowed(denied))
    }

    @Test fun nativeVadDropsSilenceAndOpusPreservesUnalignedSampleCount() {
        System.loadLibrary("tuldmi_android")
        NativeSpeech.beginCapture(sandbox)
        assertTrue(NativeSpeech.push(ShortArray(16_011), false).isEmpty())
        assertTrue(NativeSpeech.push(shortArrayOf(), true).isEmpty())
        val samples = ShortArray(16_011) { if (it % 64 < 32) 5_000 else -5_000 }
        val encoded = NativeSpeech.encode(samples)
        val decoded = NativeSpeech.decode(encoded)
        assertEquals(samples.size, decoded.size)
        assertTrue(decoded.any { it.toInt() != 0 })
    }

    @Test fun sendsAnEncryptedVisitThroughTheDesktopPairingProtocol() {
        val encoded = InstrumentationRegistry.getArguments().getString("phoneLinkOffer")
        assumeTrue("Runs only with the private lab receiver", !encoded.isNullOrEmpty())
        val offer = Base64.decode(checkNotNull(encoded), Base64.NO_WRAP).toString(Charsets.UTF_8)
        val matrix = QRCodeWriter().encode(offer, BarcodeFormat.QR_CODE, 420, 420)
        val pixels = IntArray(matrix.width * matrix.height) { index ->
            if (matrix.get(index % matrix.width, index / matrix.width)) -16777216 else -1
        }
        val source = RGBLuminanceSource(matrix.width, matrix.height, pixels)
        val code = QRCodeReader().decode(BinaryBitmap(HybridBinarizer(source))).text

        System.loadLibrary("tuldmi_android")
        val start = 1_780_000_000_000L
        val visit = store.begin(start)
        val audio = NativeSpeech.encode(ShortArray(16_000) { if (it % 80 < 40) 4_000 else -4_000 })
        store.append(visit, 420, 1_000, audio)
        store.update(visit, start + 2_000, end = true)
        val first = JSONObject(store.transfer(visit))
        reopen()
        val packet = store.transfer(visit)
        assertEquals(first.getString("id"), JSONObject(packet).getString("id"))
        val receipt = JSONObject(PhoneTransfer.send(code, packet))
        assertEquals(1, receipt.getInt("clips"))
        assertFalse(receipt.getBoolean("alreadyReceived"))
    }

    @Test fun processLossRecoversQueueAndLeavesVisitAvailableToResume() {
        val visit = store.begin(old)
        store.update(visit, old + 2_000)
        store.append(visit, 200, 1_000, audio)
        val pending = checkNotNull(store.next())
        assertTrue(runCatching { store.delete(visit) }.isFailure)
        reopen()
        val row = store.history().getJSONObject(0)
        assertTrue(row.isNull("endedAt"))
        assertEquals(Triple(visit, old, old + 2_000), store.recoverOpen())
        assertEquals(pending, checkNotNull(store.next()))
        assertTrue(store.audio(pending).contentEquals(audio))
        store.fail(pending)
        store.expire(1)
        assertEquals(1, store.history().length())
        assertNull(store.next())
        assertTrue(runCatching { store.transcript(visit, false) }.isFailure)
        store.retry()
        store.complete(checkNotNull(store.next()), speech)
        store.append(visit, 10_000, 1_000, audio)
        store.complete(checkNotNull(store.next()), "Resumed speech")
        store.update(visit, old + 11_000, end = true)
        reopen()
        assertEquals("$speech\nResumed speech", store.transcript(visit, true))
        assertEquals("[00:00:00] Unknown speaker: $speech\n[00:00:10] Unknown speaker: Resumed speech", store.transcript(visit, false))
        for (file in checkNotNull(folder.listFiles())) {
            val data = file.readBytes().toString(Charsets.ISO_8859_1)
            assertFalse(data.contains(speech))
            assertFalse(data.contains(audio.toString(Charsets.UTF_8)))
        }
        store.expire(0)
        assertEquals(1, store.history().length())
        store.expire(1)
        assertEquals(0, store.history().length())
        assertTrue(runCatching { store.audio(pending) }.isFailure)
    }

    @Test fun upgradeRestartsFromCheckpointAndReplacesTheWholeTranscriptTogether() {
        val visit = store.begin(old)
        repeat(2) { store.append(visit, it * 2_000L, 1_000, audio) }
        store.update(visit, old + 4_000, end = true)
        store.complete(checkNotNull(store.next()), "Original one")
        store.complete(checkNotNull(store.next()), "Original two")
        store.queueUpgrade(visit, PhoneModel.LARGE, chargingOnly = true)
        assertNull(store.nextUpgrade(onPower = false))
        val first = checkNotNull(store.nextUpgrade(onPower = true))
        assertTrue(store.beganUpgrade(first))
        store.saveUpgrade(first, "Replacement one", 2_000)
        reopen()
        assertEquals("Original one\nOriginal two", store.transcript(visit, true))
        assertEquals(2_000.0, store.upgradeSnapshot(null).getJSONObject(0).getDouble("etaMs"), 0.0)
        val second = checkNotNull(store.nextUpgrade(onPower = true))
        assertTrue(first.segment != second.segment)
        store.saveUpgrade(second, null, 3_000)
        assertNull(store.nextUpgrade(onPower = true))
        store.editUpgrade(visit, retry = true)
        assertEquals(second, store.nextUpgrade(onPower = true))
        store.saveUpgrade(second, "Replacement two", 3_000)
        assertEquals("Replacement one\nReplacement two", store.transcript(visit, true))
        assertEquals("large", store.history().getJSONObject(0).getString("transcriptModel"))
        assertEquals(0, store.upgradeSnapshot(null).length())
    }

    @Test fun cancelledUpgradeCannotReplaceTheTranscriptOrWriteIntoANewJob() {
        val visit = store.begin(old)
        store.append(visit, 0, 1_000, audio)
        store.update(visit, old + 2_000, end = true)
        store.complete(checkNotNull(store.next()), speech)
        store.queueUpgrade(visit, PhoneModel.SMALL, chargingOnly = false)
        val stale = checkNotNull(store.nextUpgrade(onPower = false))
        store.editUpgrade(visit, retry = false)
        store.queueUpgrade(visit, PhoneModel.LARGE, chargingOnly = false)
        store.saveUpgrade(stale, "Stale result", 2_000)
        assertEquals(speech, store.transcript(visit, true))
        assertEquals(PhoneModel.LARGE, store.nextUpgrade(onPower = false)?.model)
    }

    @Test fun aClipThatRepeatedlyKillsTheWorkerWaitsForAnExplicitRetry() {
        val visit = store.begin(old)
        store.append(visit, 0, 1_000, audio)
        store.update(visit, old + 2_000, end = true)
        store.complete(checkNotNull(store.next()), speech)
        store.queueUpgrade(visit, PhoneModel.LARGE, chargingOnly = false)
        val clip = checkNotNull(store.nextUpgrade(onPower = false))
        assertTrue(store.beganUpgrade(clip))
        reopen()
        assertEquals(clip, store.nextUpgrade(onPower = false))
        assertTrue(store.beganUpgrade(clip))
        reopen()
        assertNull(store.nextUpgrade(onPower = false))
        assertEquals(speech, store.transcript(visit, true))
        store.editUpgrade(visit, retry = true)
        assertEquals(clip, store.nextUpgrade(onPower = false))
    }

    @Test fun versionOneLibraryKeepsItsKeyVisitAndAudioAfterUpgrade() {
        val visit = store.begin(old)
        store.append(visit, 0, 1_000, audio)
        store.update(visit, old + 1_000, end = true)
        val segment = checkNotNull(store.next())
        store.complete(segment, speech)
        store.close()
        rawDb().use { oldDb ->
            oldDb.execSQL("DROP TABLE upgraded_segments")
            oldDb.execSQL("DROP TABLE upgrades")
            oldDb.execSQL("ALTER TABLE segments DROP COLUMN stems")
            oldDb.version = 1
        }
        reopen()
        assertEquals(speech, store.transcript(visit, true))
        assertTrue(store.audio(segment).contentEquals(audio))
        assertEquals(1, JSONObject(store.transfer(visit)).getInt("version"))
    }

    @Test fun mixedVisitRetainsBothStemsAcrossUpgradeAndDeletesThemWithTheVisit() {
        val visit = store.begin(old, listOf("Phone input", "Headset input"))
        val a = byteArrayOf(4, 6, 8)
        val b = byteArrayOf(13, 15, 17)
        store.append(visit, 250, 1_000, audio, listOf(a, b))
        store.update(visit, old + 2_000, end = true)
        val clip = checkNotNull(store.next())
        store.complete(clip, speech)
        store.queueUpgrade(visit, PhoneModel.SMALL, chargingOnly = true)
        assertTrue(runCatching { store.transfer(visit) }.isFailure)
        store.saveUpgrade(checkNotNull(store.nextUpgrade(onPower = true)), "Upgraded synthetic phrase", 500)
        reopen()
        val stems = store.retainedStems(clip)
        assertTrue(stems[0].contentEquals(a) && stems[1].contentEquals(b))
        val bundle = JSONObject(store.transfer(visit))
        assertEquals(2, bundle.getInt("version"))
        assertEquals(250L, bundle.getJSONArray("clips").getJSONObject(0).getLong("offsetMs"))
        assertEquals("Upgraded synthetic phrase", bundle.getJSONArray("clips").getJSONObject(0).getString("transcript"))
        store.delete(visit)
        assertTrue(runCatching { store.retainedStems(clip) }.isFailure)
    }

    @Test fun deleteDuringInferenceCannotRepublishDeletedVisit() {
        val visit = store.begin(old)
        store.append(visit, 0, 1_000, audio)
        store.update(visit, old + 2_000, end = true)
        val pending = checkNotNull(store.next())
        store.delete(visit)
        val other = store.begin(old)
        store.append(other, 0, 1_000, audio)
        store.complete(pending, speech)
        assertTrue(runCatching { store.audio(pending) }.isFailure)
        assertEquals(1, store.history().length())
        val segment = store.history().getJSONObject(0).getJSONArray("segments").getJSONObject(0)
        assertTrue(segment.isNull("text"))
        assertEquals("queued", segment.getString("status"))
    }

    @Test fun lostKeystoreKeyNeverCreatesAPlaintextFallback() {
        val visit = store.begin(old)
        store.append(visit, 0, 100, audio)
        store.close()
        KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.deleteEntry(alias)
        assertTrue(runCatching { VisitStore(sandbox, alias) }.isFailure)
    }

    @Test fun missingKeystoreKeyWithEmptyHistoryCannotBeRecreated() {
        store.close()
        KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.deleteEntry(alias)
        assertTrue(runCatching { VisitStore(sandbox, alias) }.isFailure)
        assertNull(KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.getKey(alias, null))
    }

    @Test fun existingDatabaseWithMissingVaultCannotCreateReplacementKey() {
        store.close()
        rawDb().use { it.delete("vault", "id=1", null) }
        assertTrue(runCatching { VisitStore(sandbox, alias) }.isFailure)
    }

    @Test fun databaseFilesDoNotContainAudioOrTranscriptPlaintext() {
        val visit = store.begin(old)
        val segmentAudio = "AtRest-Audio-Probe-9147".toByteArray()
        val transcript = "AtRest-Transcript-Probe-2681"
        store.append(visit, 0, 100, segmentAudio)
        val id = checkNotNull(store.next())
        store.complete(id, transcript)
        store.close()
        val files = checkNotNull(folder.listFiles()).filter { it.isFile }
        assertTrue(files.isNotEmpty())
        for (file in files) {
            val data = file.readBytes().toString(Charsets.ISO_8859_1)
            assertFalse(data.contains(transcript))
            assertFalse(data.contains(segmentAudio.toString(Charsets.ISO_8859_1)))
        }
    }

    @Test fun ciphertextSubstitutionAndTamperingAreRejected() {
        val visit = store.begin(old)
        store.append(visit, 0, 100, "first-audio".toByteArray())
        store.append(visit, 100, 100, "second-audio".toByteArray())
        val ids = listOf(checkNotNull(store.next()), checkNotNull(store.next()))
        store.close()
        rawDb().use { db ->
            db.execSQL("UPDATE segments SET audio=(SELECT audio FROM segments WHERE id=?) WHERE id=?",
                arrayOf(ids[1], ids[0]))
        }
        store = VisitStore(sandbox, alias)
        assertTrue(runCatching { store.audio(ids[0]) }.isFailure)
        store.close()
        rawDb().use { db ->
            db.execSQL("UPDATE segments SET audio=? WHERE id=?", arrayOf(byteArrayOf(1, 2, 3), ids[0]))
        }
        store = VisitStore(sandbox, alias)
        assertTrue(runCatching { store.audio(ids[0]) }.isFailure)
    }
}

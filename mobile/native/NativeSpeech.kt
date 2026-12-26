package us.spillerstech.tuldmi

import android.content.Context
import java.io.File
import java.io.FileOutputStream
import java.io.InputStream
import java.net.URL
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.MessageDigest
import java.util.concurrent.atomic.AtomicBoolean
import javax.net.ssl.HttpsURLConnection
import kotlin.concurrent.thread

internal data class SpeechClip(val offsetMs: Long, val pcm: ShortArray)

internal object NativeSpeech {
    private const val VAD = "ggml-silero-v6.2.0.bin"
    private const val MODEL = "ggml-tiny.en.bin"
    private const val URL_BASE = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/"
    private val downloading = AtomicBoolean()
    @Volatile var failure: String? = null
        private set

    fun model(context: Context) = File(context.noBackupFilesDir, MODEL)

    fun status(context: Context) = when {
        downloading.get() -> "downloading"
        model(context).isFile -> "ready"
        else -> "missing"
    }

    // Only verified bytes can acquire a final filename. Interruptions leave a
    // private .part, overwritten on a subsequent explicit retry.
    private fun install(input: InputStream, file: File, size: Long, hash: String) {
        val temp = File(file.parentFile, file.name + ".part")
        val digest = MessageDigest.getInstance("SHA-256")
        try {
            FileOutputStream(temp).use { output ->
                var count = 0L
                val buffer = ByteArray(65536)
                while (true) {
                    val n = input.read(buffer)
                    if (n < 0) break
                    count += n
                    check(count <= size)
                    digest.update(buffer, 0, n)
                    output.write(buffer, 0, n)
                }
                check(count == size && digest.digest().joinToString("") { "%02x".format(it) } == hash)
                output.fd.sync()
            }
            check(temp.renameTo(file))
        } finally {
            temp.delete()
        }
    }

    fun download(context: Context) {
        val app = context.applicationContext
        if (model(app).exists() || !downloading.compareAndSet(false, true)) return
        failure = null
        thread(name = "whisper-install") {
            try {
                check(app.noBackupFilesDir.usableSpace > 100_000_000)
                val connection = URL(URL_BASE + MODEL).openConnection() as HttpsURLConnection
                try {
                    connection.connectTimeout = 15000
                    connection.readTimeout = 30000
                    connection.useCaches = false
                    check(connection.responseCode == 200 && connection.url.protocol == "https")
                    connection.inputStream.use {
                        // Match the desktop engine's pinned Whisper Tiny English catalog entry.
                        install(it, model(app), 77_704_715,
                            "921e4cf8686fdd993dcd081a5da5b6c365bfde1162e72b08d75ac75289920b1f")
                    }
                } finally {
                    connection.disconnect()
                }
                VisitSession.get(app).kick()
            } catch (_: Exception) {
                failure = "Could not install the verified model. Check network and storage, then retry."
            } finally {
                downloading.set(false)
            }
        }
    }

    fun beginCapture(context: Context) {
        val file = File(context.noBackupFilesDir, VAD)
        if (!file.exists()) {
            context.assets.open(VAD).use {
                install(it, file, 885_098, "2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987")
            }
        }
        begin(file.absolutePath)
    }

    fun push(pcm: ShortArray, flush: Boolean): List<SpeechClip> {
        val data = ByteBuffer.wrap(segment(pcm, flush)).order(ByteOrder.LITTLE_ENDIAN)
        return buildList {
            while (data.hasRemaining()) {
                val offsetMs = data.long
                val count = data.int
                check(count in 1..data.remaining() / 2)
                val samples = ShortArray(count)
                data.asShortBuffer().get(samples)
                data.position(data.position() + count * 2)
                add(SpeechClip(offsetMs, samples))
            }
        }
    }

    private external fun begin(path: String)
    private external fun segment(pcm: ShortArray, flush: Boolean): ByteArray
    external fun encode(pcm: ShortArray): ByteArray
    external fun decode(bytes: ByteArray): ShortArray
    external fun transcribe(path: String, pcm: ShortArray): String
}

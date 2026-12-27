package us.spillerstech.tuldmi

import android.content.Context
import java.io.File
import java.io.FileOutputStream
import java.io.InputStream
import java.net.URL
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.MessageDigest
import javax.net.ssl.HttpsURLConnection
import kotlin.concurrent.thread

internal data class SpeechClip(val offsetMs: Long, val pcm: ShortArray)
internal data class DualSpeechClip(val offsetMs: Long, val durationMs: Long, val mix: ByteArray, val stems: List<ByteArray>)

internal enum class PhoneModel(val key: String, val file: String, val bytes: Long, val hash: String) {
    TINY("tiny", "ggml-tiny.en.bin", 77_704_715, "921e4cf8686fdd993dcd081a5da5b6c365bfde1162e72b08d75ac75289920b1f"),
    SMALL("small", "ggml-small.en.bin", 487_614_201, "c6138d6d58ecc8322097e0f987c32f1be8bb0a18532a3f88f734d1bbf9c41e5d"),
    LARGE("large", "ggml-large-v3-turbo-q5_0.bin", 574_041_195, "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2");

    companion object {
        fun from(key: String) = entries.first { it.key == key }
    }
}

internal object NativeSpeech {
    private const val VAD = "ggml-silero-v6.2.0.bin"
    private const val URL_BASE = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/"
    @Volatile private var downloading: PhoneModel? = null
    @Volatile var failure: String? = null
        private set

    fun model(context: Context, model: PhoneModel = PhoneModel.TINY) = File(context.noBackupFilesDir, model.file)

    fun status(context: Context, model: PhoneModel = PhoneModel.TINY) = when {
        downloading == model -> "downloading"
        model(context, model).isFile -> "ready"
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

    @Synchronized fun download(context: Context, model: PhoneModel = PhoneModel.TINY) {
        val app = context.applicationContext
        val destination = model(app, model)
        if (destination.exists() || downloading != null) return
        downloading = model
        failure = null
        thread(name = "whisper-install") {
            try {
                check(app.noBackupFilesDir.usableSpace > model.bytes + 24_000_000)
                val connection = URL(URL_BASE + model.file).openConnection() as HttpsURLConnection
                try {
                    connection.connectTimeout = 15000
                    connection.readTimeout = 30000
                    connection.useCaches = false
                    check(connection.responseCode == 200 && connection.url.protocol == "https")
                    connection.inputStream.use {
                        install(it, destination, model.bytes, model.hash)
                    }
                } finally {
                    connection.disconnect()
                }
                VisitSession.get(app).kick()
            } catch (_: Exception) {
                failure = "Could not install the verified model. Check network and storage, then retry."
            } finally {
                downloading = null
            }
        }
    }

    fun beginCapture(context: Context, dual: Boolean = false) {
        val file = File(context.noBackupFilesDir, VAD)
        if (!file.exists()) {
            context.assets.open(VAD).use {
                install(it, file, 885_098, "2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987")
            }
        }
        if (dual) beginDual(file.absolutePath) else begin(file.absolutePath)
    }

    fun pushDual(first: ShortArray, second: ShortArray, flush: Boolean): List<DualSpeechClip> {
        val data = ByteBuffer.wrap(segmentDual(first, second, flush)).order(ByteOrder.LITTLE_ENDIAN)
        fun audio(): ByteArray {
            val count = data.int
            check(count in 1..minOf(256 * 1024, data.remaining()))
            return ByteArray(count).also { data.get(it) }
        }
        return buildList {
            while (data.hasRemaining()) {
                val offset = data.long
                val duration = data.int.toLong()
                add(DualSpeechClip(offset, duration, audio(), listOf(audio(), audio())))
            }
        }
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
    private external fun beginDual(path: String)
    private external fun segment(pcm: ShortArray, flush: Boolean): ByteArray
    private external fun segmentDual(first: ShortArray, second: ShortArray, flush: Boolean): ByteArray
    external fun encode(pcm: ShortArray): ByteArray
    external fun decode(bytes: ByteArray): ShortArray
    external fun transcribe(path: String, pcm: ShortArray): String
}

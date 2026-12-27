package us.spillerstech.tuldmi

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteDatabaseCorruptException
import android.database.sqlite.SQLiteOpenHelper
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.security.KeyStore
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/**
 * Bind each ciphertext to its purpose and row. Only opaque IDs, relationships,
 * queue status and sizes are visible to SQLite, including its journal. Keep a
 * wrapped database key so polling history doesn't require a Keystore IPC per row.
 * Key access is process-wide for locked-screen recording; history authentication
 * is an independent UI/bridge check.
 */
private class VisitCipher(database: SQLiteDatabase, alias: String, allowCreate: Boolean) {
    private val key: SecretKey

    init {
        val vault = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val wrapped = database.rawQuery("SELECT wrapped FROM vault WHERE id=1", null).use {
            if (it.moveToFirst()) it.getBlob(0) else null
        }
        if (wrapped == null) {
            // A missing vault in a database that existed before SQLiteOpenHelper
            // opened it means the only copy of the data key was lost. Never
            // silently attach a new key, even if all visits were later deleted.
            check(allowCreate) { "Visit vault is missing" }
            database.rawQuery("SELECT 1 FROM visits LIMIT 1", null).use { check(!it.moveToFirst()) }
            val wrapping = vault.getKey(alias, null) as? SecretKey ?: KeyGenerator.getInstance(
                KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore",
            ).apply {
                init(KeyGenParameterSpec.Builder(
                    alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
                ).setKeySize(256).setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
            }.generateKey()
            key = KeyGenerator.getInstance("AES").apply { init(256) }.generateKey()
            database.execSQL("INSERT INTO vault VALUES(1,?)", arrayOf(seal(alias, key.encoded, wrapping)))
        } else {
            val wrapping = checkNotNull(vault.getKey(alias, null) as? SecretKey)
            key = SecretKeySpec(open(alias, wrapped, wrapping), "AES")
        }
    }

    fun seal(label: String, bytes: ByteArray, secret: SecretKey = key): ByteArray {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, secret)
        cipher.updateAAD(label.toByteArray())
        check(cipher.iv.size == 12)
        return cipher.iv + cipher.doFinal(bytes)
    }

    fun open(label: String, bytes: ByteArray, secret: SecretKey = key): ByteArray {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, secret, GCMParameterSpec(128, bytes, 0, 12))
        cipher.updateAAD(label.toByteArray())
        return cipher.doFinal(bytes, 12, bytes.size - 12)
    }
}

internal class VisitStore(context: Context, private val alias: String = "tuldmi-visits-v1") : SQLiteOpenHelper(
    context, File(context.noBackupFilesDir, "visits.db").path, null, 1,
    // Never let Android's default handler erase an unreadable recording queue.
    { throw SQLiteDatabaseCorruptException("Visit storage unavailable") },
) {
    private val db = try {
        writableDatabase
    } catch (e: Exception) {
        close()
        throw e
    }
    private val cipher = try {
        VisitCipher(db, alias, allowCreate = false)
    } catch (e: Exception) {
        close()
        throw e
    }

    override fun onConfigure(db: SQLiteDatabase) {
        db.setForeignKeyConstraintsEnabled(true)
        db.execSQL("PRAGMA temp_store=MEMORY")
        db.rawQuery("PRAGMA secure_delete=ON", null).use { check(it.moveToFirst()) }
    }

    override fun onCreate(db: SQLiteDatabase) {
        db.execSQL("CREATE TABLE vault(id INTEGER PRIMARY KEY, wrapped BLOB NOT NULL)")
        db.execSQL("CREATE TABLE visits(id INTEGER PRIMARY KEY AUTOINCREMENT, header BLOB NOT NULL)")
        db.execSQL("""CREATE TABLE segments(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            visit INTEGER NOT NULL REFERENCES visits(id) ON DELETE CASCADE,
            status TEXT NOT NULL, detail BLOB NOT NULL, audio BLOB NOT NULL)""")
        db.execSQL("CREATE INDEX by_visit ON segments(visit,id)")
        db.execSQL("CREATE INDEX by_status ON segments(status,id)")
        // SQLiteOpenHelper commits the vault with the schema. Opening an existing
        // schema never provisions a new key, even when every visit was deleted.
        VisitCipher(db, alias, allowCreate = true)
    }

    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) {
        error("Unsupported visit database")
    }

    private fun <T> transaction(block: () -> T): T {
        db.beginTransaction()
        return try {
            block().also { db.setTransactionSuccessful() }
        } finally {
            db.endTransaction()
        }
    }

    private fun unpack(label: String, data: ByteArray) =
        JSONObject(cipher.open(label, data).toString(Charsets.UTF_8))

    private fun save(id: Long, header: JSONObject) {
        val sealedHeader = cipher.seal("visit:$id", header.toString().toByteArray())
        db.execSQL("UPDATE visits SET header=? WHERE id=?", arrayOf(sealedHeader, id))
    }

    private fun headers(): List<JSONObject> {
        val rows = mutableListOf<JSONObject>()
        db.rawQuery("SELECT id,header FROM visits ORDER BY id DESC", null).use { cursor ->
            while (cursor.moveToNext()) {
                val id = cursor.getLong(0)
                rows.add(unpack("visit:$id", cursor.getBlob(1)))
            }
        }
        return rows
    }

    init {
        // Only a fresh process creates this singleton. Recover the last durable
        // heartbeat without restarting the microphone or inventing an end time.
        transaction {
            db.execSQL("UPDATE segments SET status='queued' WHERE status='processing'")
            for (row in headers()) if (row.isNull("endedAt")) {
                // A final committed segment can extend beyond the last heartbeat.
                val end = segments(row.getLong("id")).maxOfOrNull {
                    row.getLong("startedAt") + it.getLong("offsetMs") + it.getLong("durationMs")
                } ?: 0L
                row.put("endedAt", maxOf(end, row.getLong("last"))).put("interrupted", true)
                save(row.getLong("id"), row)
            }
        }
    }

    @Synchronized fun begin(start: Long): Long = transaction {
        val id = db.insertOrThrow("visits", null, ContentValues().apply { put("header", byteArrayOf()) })
        save(id, JSONObject().put("id", id).put("startedAt", start).put("last", start)
            .put("endedAt", JSONObject.NULL).put("interrupted", false))
        id
    }

    @Synchronized fun update(id: Long, time: Long, end: Boolean = false, interrupted: Boolean = false) {
        val header = db.rawQuery("SELECT header FROM visits WHERE id=?", arrayOf(id.toString())).use {
            check(it.moveToFirst())
            unpack("visit:$id", it.getBlob(0))
        }
        header.put("last", time)
        if (end) header.put("endedAt", time).put("interrupted", interrupted)
        save(id, header)
    }

    @Synchronized fun append(visit: Long, offsetMs: Long, durationMs: Long, audio: ByteArray) = transaction {
        val id = db.insertOrThrow("segments", null, ContentValues().apply {
            put("visit", visit)
            put("status", "queued")
            put("detail", byteArrayOf())
            put("audio", byteArrayOf())
        })
        val detail = JSONObject().put("offsetMs", offsetMs).put("durationMs", durationMs)
            .put("text", JSONObject.NULL)
        db.execSQL("UPDATE segments SET detail=?,audio=? WHERE id=?", arrayOf(
            cipher.seal("detail:$visit:$id", detail.toString().toByteArray()),
            cipher.seal("audio:$visit:$id", audio), id,
        ))
    }

    @Synchronized fun next(): Long? = transaction {
        val id = db.rawQuery("SELECT id FROM segments WHERE status='queued' ORDER BY id LIMIT 1", null).use {
            if (it.moveToFirst()) it.getLong(0) else null
        }
        if (id != null) db.execSQL("UPDATE segments SET status='processing' WHERE id=?", arrayOf(id))
        id
    }

    @Synchronized fun audio(id: Long): ByteArray =
        db.rawQuery("SELECT visit,audio FROM segments WHERE id=?", arrayOf(id.toString())).use {
            check(it.moveToFirst())
            cipher.open("audio:${it.getLong(0)}:$id", it.getBlob(1))
        }

    @Synchronized fun complete(id: Long, text: String) {
        db.rawQuery("SELECT visit,detail FROM segments WHERE id=?", arrayOf(id.toString())).use {
            if (!it.moveToFirst()) return // Deleted while inference was running.
            val label = "detail:${it.getLong(0)}:$id"
            val detail = unpack(label, it.getBlob(1)).put("text", text)
            db.execSQL("UPDATE segments SET detail=?,status='done' WHERE id=?",
                arrayOf(cipher.seal(label, detail.toString().toByteArray()), id))
        }
    }

    @Synchronized fun fail(id: Long) =
        db.execSQL("UPDATE segments SET status='failed' WHERE id=?", arrayOf(id))

    @Synchronized fun retry() = db.execSQL("UPDATE segments SET status='queued' WHERE status='failed'")

    private fun segments(visit: Long): List<JSONObject> {
        val rows = mutableListOf<JSONObject>()
        db.rawQuery("SELECT id,status,detail FROM segments WHERE visit=? ORDER BY id",
            arrayOf(visit.toString())).use {
            while (it.moveToNext()) {
                val id = it.getLong(0)
                rows.add(unpack("detail:$visit:$id", it.getBlob(2))
                    .put("id", id).put("status", it.getString(1)))
            }
        }
        return rows
    }

    @Synchronized fun history(): JSONArray {
        val visits = JSONArray()
        for (visit in headers()) {
            visit.remove("last")
            visit.remove("transferId")
            visits.put(visit.put("segments", JSONArray(segments(visit.getLong("id")))))
        }
        return visits
    }

    @Synchronized fun transfer(visit: Long): String = transaction {
        val header = db.rawQuery("SELECT header FROM visits WHERE id=?", arrayOf(visit.toString())).use {
            check(it.moveToFirst()) { "This visit was deleted." }
            unpack("visit:$visit", it.getBlob(0))
        }
        check(!header.isNull("endedAt")) { "Stop recording before sending this visit." }
        val id = header.optString("transferId").ifEmpty {
            UUID.randomUUID().toString().also { header.put("transferId", it); save(visit, header) }
        }
        var encodedBytes = 0
        val clips = JSONArray()
        db.rawQuery("SELECT id,detail,audio FROM segments WHERE visit=? ORDER BY id",
            arrayOf(visit.toString())).use {
            while (it.moveToNext()) {
                val row = it.getLong(0)
                val detail = unpack("detail:$visit:$row", it.getBlob(1))
                val opus = cipher.open("audio:$visit:$row", it.getBlob(2))
                try {
                    encodedBytes += ((opus.size + 2) / 3) * 4
                    check(encodedBytes + clips.length() * 96 + 256 <= 24 * 1024 * 1024) {
                        "This visit is too large to send."
                    }
                    clips.put(JSONObject().put("offsetMs", detail.getLong("offsetMs"))
                        .put("durationMs", detail.getLong("durationMs"))
                        .put("opus", Base64.encodeToString(opus, Base64.NO_WRAP)))
                } finally {
                    opus.fill(0)
                }
            }
        }
        check(clips.length() > 0) { "This visit has no speech clips to send." }
        JSONObject().put("version", 1).put("id", id).put("startedAtMs", header.getLong("startedAt"))
            .put("endedAtMs", header.getLong("endedAt")).put("clips", clips).toString()
    }

    @Synchronized fun transcript(visit: Long, plain: Boolean): String {
        check(!headers().first { it.getLong("id") == visit }.isNull("endedAt"))
        val rows = segments(visit)
        check(rows.all { it.getString("status") == "done" })
        return visitTranscript(rows.map { it.getLong("offsetMs") to it.getString("text") }, plain)
            .also { check(it.isNotBlank()) }
    }

    @Synchronized fun delete(visit: Long) {
        val row = headers().first { it.getLong("id") == visit }
        check(!row.isNull("endedAt"))
        db.delete("visits", "id=?", arrayOf(visit.toString()))
    }

    @Synchronized fun expire(days: Int) {
        if (days == 0) return
        val cutoff = System.currentTimeMillis() - days * 86_400_000L
        for (visit in headers()) {
            if (visit.isNull("endedAt") || visit.getLong("endedAt") >= cutoff) continue
            db.execSQL("""DELETE FROM visits WHERE id=? AND NOT EXISTS
                (SELECT 1 FROM segments WHERE visit=visits.id AND status!='done')""",
                arrayOf(visit.getLong("id")))
        }
    }
}

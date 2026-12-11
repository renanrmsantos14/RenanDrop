package dev.renandrop.app

import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.DatabaseUtils
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
import dev.renandrop.protocol.clip.ClipItem
import dev.renandrop.protocol.clip.ClipStore
import dev.renandrop.protocol.clip.NewItem
import dev.renandrop.protocol.clip.Outgoing
import dev.renandrop.protocol.clip.PREVIEW_CHARS
import dev.renandrop.protocol.clip.Upsert
import dev.renandrop.protocol.clip.fold
import java.io.File

private const val DAY = 86_400_000L

/**
 * Histórico da área de transferência em SQLite (`dir/historico.db`); imagem e arquivo ficam em `dir/blobs/<id>`.
 * Mesmas regras do `MemoryClipStore` (a referência do contrato): `copiado_aqui` só nasce em [copyHere] e em
 * [touch] com marca; [upsert] nunca o altera; apagar deixa a lápide (id, ts e data) e zera o resto.
 * `dir` deve ficar fora do backup do sistema (`noBackupFilesDir`). Toda escrita é síncrona e pode lançar
 * exceção: chame fora da thread principal.
 */
class SqliteClipStore(ctx: Context, private val dir: File) : ClipStore {
    private val blobDir = File(dir, "blobs").also { it.mkdirs() }

    private class Helper(ctx: Context, path: String) : SQLiteOpenHelper(ctx, path, null, 2) {
        override fun onCreate(db: SQLiteDatabase) {
            db.execSQL(
                "CREATE TABLE items(id TEXT PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL, mime TEXT NOT NULL, " +
                    "size INTEGER NOT NULL, text TEXT, search TEXT NOT NULL, ts INTEGER NOT NULL, " +
                    "pinned INTEGER NOT NULL DEFAULT 0, deleted_at INTEGER, copiado_aqui INTEGER, " +
                    "blob_size INTEGER NOT NULL DEFAULT 0, origin TEXT NOT NULL, destinos TEXT)",
            )
            db.execSQL("CREATE INDEX items_ts ON items(ts DESC)")
            db.execSQL("CREATE TABLE settings(k TEXT PRIMARY KEY, v TEXT NOT NULL)")
        }

        override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) {
            if (oldVersion < 2) db.execSQL("ALTER TABLE items ADD COLUMN destinos TEXT")
        }
    }

    private val db: SQLiteDatabase = run {
        dir.mkdirs()
        Helper(ctx, File(dir, "historico.db").path).writableDatabase
    }

    /** Coluna `destinos`: `null` = todos; senão `,id,id,`, e cada id se procura por [destKey] (o id inteiro, entre vírgulas). */
    private fun dests(to: Set<String>?): String? = to?.joinToString(",", ",", ",")

    private fun destKey(peer: String) = ",$peer,"

    private val goesTo = "(destinos IS NULL OR instr(destinos, ?) > 0)"

    private class Cur(val ts: Long, val deletedAt: Long?)

    private fun blobFile(id: String): File {
        val safe = id.filter { it.isLetterOrDigit() }
        require(safe.isNotEmpty()) { "id inválido" }
        return File(blobDir, safe)
    }

    private fun cursor(id: String): Cur? = db.rawQuery("SELECT ts, deleted_at FROM items WHERE id=?", arrayOf(id)).use {
        if (it.moveToFirst()) Cur(it.getLong(0), if (it.isNull(1)) null else it.getLong(1)) else null
    }

    @Synchronized
    override fun setting(k: String): String? =
        db.rawQuery("SELECT v FROM settings WHERE k=?", arrayOf(k)).use { if (it.moveToFirst()) it.getString(0) else null }

    @Synchronized
    override fun setSetting(k: String, v: String) {
        db.execSQL("INSERT OR REPLACE INTO settings(k, v) VALUES(?, ?)", arrayOf<Any?>(k, v))
    }

    private fun put(id: String, n: NewItem, size: Long, ts: Long, blob: ByteArray?, copiado: Long?, to: Set<String>? = null) {
        if (blob != null) writeBlob(id, blob)
        val v = ContentValues().apply {
            put("id", id)
            put("kind", n.kind)
            put("name", n.name)
            put("mime", n.mime)
            put("size", size)
            put("text", n.text)
            put("search", fold("${n.text ?: ""} ${n.name}"))
            put("ts", ts)
            put("pinned", 0)
            putNull("deleted_at")
            if (copiado == null) putNull("copiado_aqui") else put("copiado_aqui", copiado)
            put("blob_size", blob?.size ?: 0)
            put("origin", n.origin)
            put("destinos", dests(to))
        }
        db.insertWithOnConflict("items", null, v, SQLiteDatabase.CONFLICT_REPLACE)
    }

    private fun writeBlob(id: String, data: ByteArray) {
        val f = blobFile(id)
        val tmp = File(blobDir, "${f.name}.tmp")
        tmp.writeBytes(data)
        if (!tmp.renameTo(f)) {
            f.delete()
            if (!tmp.renameTo(f)) throw java.io.IOException("não consegui gravar o conteúdo")
        }
    }

    @Synchronized
    override fun upsert(id: String, n: NewItem, size: Long, ts: Long, blob: ByteArray?): Upsert {
        val cur = cursor(id)
        if (cur == null || (cur.deletedAt != null && ts > cur.deletedAt)) {
            put(id, n, size, ts, blob, null)
            return Upsert.INSERTED
        }
        if (cur.deletedAt == null && ts > cur.ts) {
            db.execSQL("UPDATE items SET ts=?, origin=? WHERE id=?", arrayOf<Any?>(ts, n.origin, id))
            return Upsert.BUMPED
        }
        return Upsert.UNCHANGED
    }

    @Synchronized
    override fun copyHere(id: String, n: NewItem, size: Long, now: Long, marca: Long, blob: ByteArray?, to: Set<String>?) {
        // Marca e destino juntos: com a marca nova e o destino antigo, o item iria a quem não foi escolhido.
        db.beginTransaction()
        try {
            val known = touch(id, n.origin, now, marca)
            if (known) db.execSQL("UPDATE items SET destinos=? WHERE id=?", arrayOf<Any?>(dests(to), id))
            db.setTransactionSuccessful()
            if (known) return
        } finally {
            db.endTransaction()
        }
        val del = cursor(id)?.deletedAt
        // Sem estourar o Long se a lápide veio com hora absurda.
        val after = if (del == null) 0L else if (del == Long.MAX_VALUE) del else del + 1
        put(id, n, size, maxOf(now, after), blob, marca, to)
    }

    @Synchronized
    override fun touch(id: String, origin: String, now: Long, marca: Long?): Boolean {
        val cur = cursor(id)
        if (cur == null || cur.deletedAt != null) return false
        if (marca != null) {
            db.execSQL("UPDATE items SET ts=?, origin=?, copiado_aqui=? WHERE id=?", arrayOf<Any?>(maxOf(cur.ts, now), origin, marca, id))
        } else {
            db.execSQL("UPDATE items SET ts=?, origin=? WHERE id=?", arrayOf<Any?>(maxOf(cur.ts, now), origin, id))
        }
        return true
    }

    @Synchronized
    override fun outgoing(id: String, desde: Long, peer: String): Outgoing? {
        val row = db.rawQuery(
            "SELECT kind, name, mime, copiado_aqui, text, blob_size FROM items WHERE id=? AND deleted_at IS NULL AND copiado_aqui >= ? AND $goesTo",
            arrayOf(id, desde.toString(), destKey(peer)),
        ).use { c ->
            if (!c.moveToFirst()) null
            else arrayOf<Any?>(c.getString(0), c.getString(1), c.getString(2), c.getLong(3), if (c.isNull(4)) null else c.getString(4), c.getLong(5))
        } ?: return null
        val blob = if ((row[5] as Long) > 0) blobFile(id).takeIf { it.isFile }?.readBytes() ?: return null else null
        return Outgoing(row[0] as String, row[1] as String, row[2] as String, row[3] as Long, row[4] as String?, blob)
    }

    @Synchronized
    override fun inventory(desde: Long, limit: Int, peer: String): List<Pair<String, Long>> = db.rawQuery(
        "SELECT id, copiado_aqui FROM items WHERE deleted_at IS NULL AND copiado_aqui >= ? AND $goesTo ORDER BY copiado_aqui DESC LIMIT ${limit.coerceAtLeast(0)}",
        arrayOf(desde.toString(), destKey(peer)),
    ).use { c ->
        val l = ArrayList<Pair<String, Long>>()
        while (c.moveToNext()) l.add(c.getString(0) to c.getLong(1))
        l
    }

    @Synchronized
    override fun lastCopiedHere(): Long = DatabaseUtils.longForQuery(db, "SELECT COALESCE(MAX(copiado_aqui), 0) FROM items", null)

    @Synchronized
    override fun hasRow(id: String): Long? = cursor(id)?.let { maxOf(it.ts, it.deletedAt ?: 0L) }

    private fun item(c: Cursor) = ClipItem(
        c.getString(0), c.getString(1), c.getString(2), c.getString(3), c.getLong(4),
        if (c.isNull(5)) null else c.getString(5).take(PREVIEW_CHARS), c.getLong(6), c.getInt(7) != 0, c.getString(8),
    )

    private val cols = "id, kind, name, mime, size, substr(text, 1, $PREVIEW_CHARS), ts, pinned, origin"

    @Synchronized
    override fun history(query: String, kind: String?, limit: Int): List<ClipItem> {
        val q = fold(query.trim())
        val where = StringBuilder("deleted_at IS NULL")
        val args = ArrayList<String>()
        if (!kind.isNullOrEmpty()) {
            where.append(" AND kind=?")
            args.add(kind)
        }
        if (q.isNotEmpty()) {
            where.append(" AND instr(search, ?) > 0")
            args.add(q)
        }
        return db.rawQuery(
            "SELECT $cols FROM items WHERE $where ORDER BY pinned DESC, ts DESC, id LIMIT ${limit.coerceAtLeast(0)}",
            args.toTypedArray(),
        ).use { c ->
            val l = ArrayList<ClipItem>()
            while (c.moveToNext()) l.add(item(c))
            l
        }
    }

    @Synchronized
    override fun get(id: String): ClipItem? =
        db.rawQuery("SELECT $cols FROM items WHERE id=? AND deleted_at IS NULL", arrayOf(id)).use { if (it.moveToFirst()) item(it) else null }

    @Synchronized
    override fun fullText(id: String): String? =
        db.rawQuery("SELECT text FROM items WHERE id=? AND deleted_at IS NULL", arrayOf(id)).use {
            if (it.moveToFirst() && !it.isNull(0)) it.getString(0) else null
        }

    @Synchronized
    override fun blob(id: String): ByteArray? {
        val has = db.rawQuery("SELECT 1 FROM items WHERE id=? AND deleted_at IS NULL AND blob_size > 0", arrayOf(id)).use { it.moveToFirst() }
        return if (has) blobFile(id).takeIf { it.isFile }?.readBytes() else null
    }

    @Synchronized
    override fun setPinned(id: String, pinned: Boolean) {
        db.execSQL("UPDATE items SET pinned=? WHERE id=? AND deleted_at IS NULL", arrayOf<Any?>(if (pinned) 1 else 0, id))
    }

    private val tombstone = "deleted_at=MAX(CAST(? AS INTEGER), ts), text=NULL, search='', name='', mime='', pinned=0, copiado_aqui=NULL, destinos=NULL, blob_size=0"

    @Synchronized
    override fun delete(id: String, now: Long) {
        db.execSQL("UPDATE items SET $tombstone WHERE id=?", arrayOf<Any?>(now, id))
        blobFile(id).delete()
    }

    @Synchronized
    override fun clearUnpinned(now: Long): Int {
        val ids = db.rawQuery("SELECT id FROM items WHERE deleted_at IS NULL AND pinned=0", null).use { c ->
            val l = ArrayList<String>()
            while (c.moveToNext()) l.add(c.getString(0))
            l
        }
        if (ids.isEmpty()) return 0
        db.beginTransaction()
        try {
            db.execSQL("UPDATE items SET $tombstone WHERE deleted_at IS NULL AND pinned=0", arrayOf<Any?>(now))
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
        ids.forEach { blobFile(it).delete() }
        return ids.size
    }

    @Synchronized
    override fun purge(now: Long, days: Long, maxBytes: Long): Int {
        val cutoff = (now - maxOf(days, 1) * DAY).toString()
        var n = db.delete(
            "items",
            "(deleted_at IS NOT NULL AND deleted_at < ?) OR (deleted_at IS NULL AND pinned=0 AND ts < ?)",
            arrayOf(cutoff, cutoff),
        )
        if (maxBytes > 0) {
            var total = DatabaseUtils.longForQuery(db, "SELECT COALESCE(SUM(blob_size), 0) FROM items", null)
            while (total > maxBytes) {
                val victim = db.rawQuery(
                    "SELECT id, blob_size FROM items WHERE deleted_at IS NULL AND pinned=0 AND blob_size > 0 ORDER BY ts ASC LIMIT 1",
                    null,
                ).use { if (it.moveToFirst()) it.getString(0) to it.getLong(1) else null } ?: break
                db.delete("items", "id=?", arrayOf(victim.first))
                total -= victim.second
                n++
            }
        }
        // Conteúdo órfão: linha apagada, expirada ou nunca gravada.
        val keep = db.rawQuery("SELECT id FROM items WHERE blob_size > 0", null).use { c ->
            val s = HashSet<String>()
            while (c.moveToNext()) s.add(c.getString(0).filter { it.isLetterOrDigit() })
            s
        }
        blobDir.listFiles()?.forEach { if (it.name !in keep) it.delete() }
        return n
    }
}

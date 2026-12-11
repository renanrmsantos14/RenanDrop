package dev.renandrop.app

import android.content.ClipData
import android.content.ClipDescription
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.os.PersistableBundle
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import dev.renandrop.protocol.clip.Payload
import java.io.File
import java.io.FileNotFoundException

/**
 * Serve, só para leitura, os arquivos de `cache/clip/<id>/<nome>` a quem colar imagem ou arquivo vindos de
 * outro aparelho. Só aceita dois segmentos e confere o caminho canônico: nada fora dessa pasta sai.
 */
class ClipFiles : ContentProvider() {
    private fun file(uri: Uri): File {
        val root = File(context!!.cacheDir, "clip").canonicalFile
        val seg = uri.pathSegments
        if (seg.size != 2) throw FileNotFoundException()
        val f = File(File(root, seg[0]), seg[1]).canonicalFile
        if (f.parentFile?.parentFile != root || !f.isFile) throw FileNotFoundException()
        return f
    }

    override fun onCreate() = true

    override fun getType(uri: Uri): String {
        val ext = MimeTypeMap.getFileExtensionFromUrl(uri.lastPathSegment?.replace(" ", "_") ?: "")
        return MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext.lowercase()) ?: "application/octet-stream"
    }

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        if (mode != "r") throw SecurityException("somente leitura")
        return ParcelFileDescriptor.open(file(uri), ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun query(uri: Uri, projection: Array<out String>?, selection: String?, selectionArgs: Array<out String>?, sortOrder: String?): Cursor {
        val f = file(uri)
        val cols = projection ?: arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        val c = MatrixCursor(cols)
        c.addRow(Array<Any?>(cols.size) { i -> if (cols[i] == OpenableColumns.SIZE) f.length() else f.name })
        return c
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = throw UnsupportedOperationException()
    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?) = 0
    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?) = 0
}

/** Resultado de pôr um item do histórico na área de transferência do sistema. */
enum class ClipCopyResult { OK, GONE, FAILED }

/** Põe e tira conteúdo da área de transferência do sistema. */
object ClipSystem {
    private val main = Handler(Looper.getMainLooper())

    /** Id do último conteúdo posto na área de transferência do sistema: o arquivo dele não é apagado (quem cola ainda lê). */
    @Volatile
    private var lastApplied: String? = null

    /** Monta o `ClipData` do conteúdo. Grava em disco (imagem e arquivo): chame fora da thread principal. */
    fun build(ctx: Context, id: String, p: Payload, sensitive: Boolean = false): ClipData = when (p) {
        is Payload.Text -> ClipData.newPlainText("RenanDrop", p.text)
        is Payload.Image -> ClipData.newUri(ctx.contentResolver, "RenanDrop", share(ctx, id, "imagem.png", p.png))
        is Payload.File -> ClipData(
            ClipDescription(p.name, arrayOf(p.mime.ifEmpty { "application/octet-stream" })),
            ClipData.Item(share(ctx, id, p.name, p.bytes)),
        )
    }.also {
        lastApplied = id
        // Fora do histórico do teclado e das prévias do sistema.
        if (sensitive) it.description.extras = PersistableBundle().apply { putBoolean(ClipIntake.SENSITIVE, true) }
    }

    /** Põe no sistema (de qualquer thread). `done(true)` = o sistema aceitou; `false` = recusou. Chamado na thread principal. */
    fun set(ctx: Context, data: ClipData, done: ((Boolean) -> Unit)? = null) {
        val app = ctx.applicationContext
        main.post {
            val ok = try {
                (app.getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager).setPrimaryClip(data)
                true
            } catch (_: Exception) {
                false
            }
            done?.invoke(ok)
        }
    }

    private fun dirName(id: String) = id.filter { it.isLetterOrDigit() }.ifEmpty { "x" }

    /** O item foi apagado: tira também o arquivo servido a quem cola. */
    fun forget(ctx: Context, id: String) {
        if (id == lastApplied) return
        File(File(ctx.cacheDir, "clip"), dirName(id)).deleteRecursively()
    }

    /** Mantém no cache só os arquivos dos ids em `keep` (o que sobrou depois de "Limpar"). */
    fun prune(ctx: Context, keep: Set<String>) {
        val kept = (keep + listOfNotNull(lastApplied)).map { dirName(it) }.toSet()
        File(ctx.cacheDir, "clip").listFiles()?.filter { it.name !in kept }?.forEach { it.deleteRecursively() }
    }

    private fun share(ctx: Context, id: String, name: String, data: ByteArray): Uri {
        val root = File(ctx.cacheDir, "clip")
        val sub = dirName(id)
        val safe = cleanClipName(name)
        val dir = File(root, sub)
        dir.mkdirs()
        File(dir, safe).writeBytes(data)
        // Guarda só os 12 mais recentes (o que acabou de ser gravado fica).
        root.listFiles()?.filter { it.name != sub }?.sortedByDescending { it.lastModified() }?.drop(11)?.forEach { it.deleteRecursively() }
        return Uri.Builder().scheme("content").authority("${ctx.packageName}.files").appendPath(sub).appendPath(safe).build()
    }
}

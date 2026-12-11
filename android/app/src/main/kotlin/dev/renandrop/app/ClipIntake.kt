package dev.renandrop.app

import android.content.ClipData
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.provider.OpenableColumns
import dev.renandrop.protocol.clip.LocalCopy
import dev.renandrop.protocol.clip.MAX_TEXT
import java.io.ByteArrayOutputStream
import java.io.InputStream

/**
 * Converte a área de transferência e os compartilhamentos em [LocalCopy]. Lê sempre por `ContentResolver`
 * (nunca por caminho vindo de fora) e com teto de bytes. Chame fora da thread principal.
 */
object ClipIntake {
    class Result(val copy: LocalCopy?, val error: String? = null)

    /** Extra que o sistema põe em cópias de senha e dados sensíveis. */
    const val SENSITIVE = "android.content.extra.IS_SENSITIVE"

    /** Texto, imagem (vira PNG) ou arquivo do item 0. Cópia marcada como sensível não é lida nem enviada. */
    fun fromClip(ctx: Context, clip: ClipData?, capBytes: Int): Result {
        if (clip == null || clip.itemCount == 0) return Result(null, "A área de transferência está vazia.")
        if (clip.description?.extras?.getBoolean(SENSITIVE, false) == true) return Result(null, "Cópia marcada como sensível: não enviada.")
        val item = clip.getItemAt(0)
        val uri = item.uri
        if (uri != null) return fromUri(ctx, uri, clip.description?.getMimeType(0), capBytes)
        val t = item.coerceToText(ctx)?.toString().orEmpty()
        if (t.isBlank()) return Result(null, "A área de transferência está vazia.")
        if (t.toByteArray().size > MAX_TEXT) return Result(null, "Texto grande demais (limite de ${MAX_TEXT / 1048576} MB).")
        return Result(LocalCopy.text(t))
    }

    fun fromUri(ctx: Context, uri: Uri, mimeHint: String?, capBytes: Int): Result {
        if (!uriAllowed(uri.scheme, uri.authority, ctx.packageName)) return Result(null, "Origem não suportada.")
        val cr = ctx.contentResolver
        val mime = (cr.getType(uri) ?: mimeHint ?: "application/octet-stream").lowercase()
        var raw: String? = null
        try {
            cr.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) raw = it.getString(0) }
        } catch (_: Exception) {
        }
        val name = cleanClipName(raw?.takeIf { it.isNotBlank() } ?: uri.lastPathSegment)
        val bytes = try {
            cr.openInputStream(uri)?.use { readCapped(it, capBytes) } ?: return Result(null, "Não consegui abrir o conteúdo.")
        } catch (_: OutOfMemoryError) {
            return Result(null, "Sem memória para ler o conteúdo.")
        } catch (_: Exception) {
            return Result(null, "Não consegui ler o conteúdo.")
        } ?: return Result(null, "Grande demais (limite de ${capBytes / 1048576} MB).")
        if (bytes.isEmpty()) return Result(null, "O conteúdo está vazio.")
        return try {
            when (intakeKind(mime, name, bytes.size)) {
                IntakeKind.PNG -> Result(LocalCopy.image(bytes))
                IntakeKind.IMAGE -> Result(toPng(bytes, capBytes)?.let { LocalCopy.image(it) } ?: LocalCopy.file(name, mime, bytes))
                IntakeKind.TEXT -> Result(LocalCopy.text(String(bytes, Charsets.UTF_8)))
                IntakeKind.FILE -> Result(LocalCopy.file(name, mime, bytes))
            }
        } catch (_: OutOfMemoryError) {
            Result(null, "Sem memória para ler o conteúdo.")
        }
    }

    /** `null` = não vale converter (grande demais ou não decodifica): vai o arquivo original. */
    private fun toPng(bytes: ByteArray, capBytes: Int): ByteArray? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        if (!worthConverting(bounds.outWidth, bounds.outHeight, capBytes)) return null
        val bmp = try {
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        } catch (_: OutOfMemoryError) {
            null
        } ?: return null
        val out = ByteArrayOutputStream()
        bmp.compress(Bitmap.CompressFormat.PNG, 100, out)
        bmp.recycle()
        return out.toByteArray().takeIf { it.size <= minOf(capBytes, PNG_MAX) }
    }

    /** Lê até `cap` bytes; `null` se passar do limite. */
    private fun readCapped(i: InputStream, cap: Int): ByteArray? {
        val o = ByteArrayOutputStream()
        val buf = ByteArray(64 * 1024)
        while (true) {
            val n = i.read(buf)
            if (n < 0) break
            if (o.size() + n > cap) return null
            o.write(buf, 0, n)
        }
        return o.toByteArray()
    }
}

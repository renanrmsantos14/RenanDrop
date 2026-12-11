package dev.renandrop.protocol.clip

import dev.renandrop.protocol.Json
import dev.renandrop.protocol.ProtocolException
import dev.renandrop.protocol.boolOr
import dev.renandrop.protocol.hex
import dev.renandrop.protocol.list
import dev.renandrop.protocol.long
import dev.renandrop.protocol.longOr
import dev.renandrop.protocol.obj
import dev.renandrop.protocol.sha256
import dev.renandrop.protocol.str

/** Mensagens do canal (dentro da sessão cifrada) e os tipos que o app usa. Ver docs/protocolo.md. */

/** Bloco de imagem ou arquivo: quadro tipo 2 = id(16) ‖ posição(u32 BE) ‖ dados. */
internal const val CHUNK = 256 * 1024
internal const val CHUNK_HEAD = 20
const val MAX_TEXT = 1024 * 1024
internal const val INVENTORY = 200

/** Imagem recebida acima disso é recusada antes de alguém decodificar. */
internal const val MAX_PIXELS = 50_000_000L

internal data class ClipMeta(
    val id: String,
    val ts: Long,
    val kind: String,
    val mime: String = "",
    val name: String = "",
    val size: Long = 0,
    /** `true` = acabou de ser copiado (aplicar na área de transferência); `false` = reposição. */
    val live: Boolean = false,
    val text: String? = null,
)

internal sealed interface ClipMsg {
    data class Inv(val items: List<Pair<String, Long>>) : ClipMsg
    data class Want(val ids: List<String>) : ClipMsg
    data class Item(val meta: ClipMeta) : ClipMsg
    data object Ping : ClipMsg
    data object Pong : ClipMsg

    /** Mensagem de versão futura: ignorada. */
    data object Other : ClipMsg

    fun encode(): ByteArray = Json.write(
        when (this) {
            is Inv -> linkedMapOf("t" to "inv", "items" to items.map { listOf(it.first, it.second) })
            is Want -> linkedMapOf("t" to "want", "ids" to ids)
            is Item -> linkedMapOf<String, Any?>(
                "t" to "clip", "id" to meta.id, "ts" to meta.ts, "kind" to meta.kind, "mime" to meta.mime,
                "name" to meta.name, "size" to meta.size, "live" to meta.live,
            ).also { if (meta.text != null) it["text"] = meta.text }
            Ping -> linkedMapOf("t" to "ping")
            Pong -> linkedMapOf("t" to "pong")
            Other -> throw IllegalStateException("só se recebe")
        },
    )

    companion object {
        fun decode(b: ByteArray, off: Int = 0, len: Int = b.size): ClipMsg {
            val o = Json.parse(b, off, len).obj()
            return when (o.str("t")) {
                "inv" -> Inv(
                    o.list("items").map {
                        val l = it as? List<*>
                        val id = l?.getOrNull(0) as? String
                        val ts = l?.getOrNull(1) as? Long
                        if (l?.size != 2 || id == null || ts == null) throw ProtocolException("inventário inválido")
                        id to ts
                    },
                )
                "want" -> Want(o.list("ids").map { it as? String ?: throw ProtocolException("pedido inválido") })
                "clip" -> Item(
                    ClipMeta(
                        id = o.str("id"),
                        ts = o.long("ts"),
                        kind = o.str("kind"),
                        mime = o["mime"] as? String ?: "",
                        name = o["name"] as? String ?: "",
                        size = o.longOr("size", 0),
                        live = o.boolOr("live", false),
                        text = o["text"] as? String,
                    ),
                )
                "ping" -> Ping
                "pong" -> Pong
                else -> Other
            }
        }
    }
}

/** Conteúdo de um item. */
sealed interface Payload {
    data class Text(val text: String) : Payload
    class Image(val png: ByteArray) : Payload
    class File(val name: String, val mime: String, val bytes: ByteArray) : Payload
}

/** Avisos para o app, chamados nas threads do canal. */
sealed interface ClipEvent {
    data object History : ClipEvent

    /** Colocar na área de transferência do sistema (o app ignora a mudança que ele mesmo causou). */
    data class Apply(val id: String, val payload: Payload) : ClipEvent

    /** Mudou pausa, chave de aparelho ou conexão. */
    data object State : ClipEvent
}

/** Cópia feita neste aparelho; use [text], [image] ou [file]. */
class LocalCopy private constructor(
    val kind: String,
    val name: String,
    val mime: String,
    val text: String?,
    val bytes: ByteArray?,
    /** Marcado como sensível pelo sistema: não é guardado nem enviado. */
    val sensitive: Boolean,
) {
    companion object {
        fun text(t: String, sensitive: Boolean = false) = LocalCopy("text", "", "text/plain", t, null, sensitive)

        fun image(png: ByteArray, sensitive: Boolean = false) = LocalCopy("image", "", "image/png", null, png, sensitive)

        fun file(name: String, mime: String, bytes: ByteArray, sensitive: Boolean = false) =
            LocalCopy("file", name, mime, null, bytes, sensitive)
    }
}

/** Id = SHA-256(kind ‖ 0 ‖ name ‖ 0 ‖ conteúdo), primeiros 16 bytes em hex. */
internal fun contentId(kind: String, name: String, payload: ByteArray): String {
    val zero = byteArrayOf(0)
    return sha256(kind.toByteArray(), zero, name.toByteArray(), zero, payload).hex().take(32)
}

/** Código (e id de item) de 32 caracteres hexadecimais minúsculos. */
internal fun validCode(c: String): Boolean = c.length == 32 && c.all { it in '0'..'9' || it in 'a'..'f' }

/** Nome de arquivo vindo da rede: só um componente, sem nada que vire caminho ou fluxo no Windows. */
internal fun safeName(n: String): Boolean =
    n.isNotEmpty() && n != "." && n != ".." && n.toByteArray().size <= 255 && n.none { badNameChar(it) }

internal fun badNameChar(c: Char): Boolean = c.isISOControl() || c == '/' || c == '\\' || c == ':'

private val PNG_MAGIC = byteArrayOf(0x89.toByte(), 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a)

/** Pixels declarados no cabeçalho de um PNG (`null` = não é PNG). */
internal fun pngPixels(b: ByteArray): Long? {
    if (b.size < 24 || !b.copyOf(8).contentEquals(PNG_MAGIC)) return null
    fun n(at: Int): Long = (0 until 4).fold(0L) { acc, i -> (acc shl 8) or (b[at + i].toLong() and 0xff) }
    val (w, h) = n(16) to n(20)
    // Dimensão acima de 2^31 nem existe em PNG, e o produto estouraria o Long.
    return if (w > Int.MAX_VALUE || h > Int.MAX_VALUE) Long.MAX_VALUE else w * h
}

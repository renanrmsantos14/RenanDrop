package dev.renandrop.protocol.clip

import java.text.Normalizer

const val PREVIEW_CHARS = 2000
internal const val DAY_MS = 86_400_000L

/** Item do histórico, como a lista o mostra. */
data class ClipItem(
    val id: String,
    /** text, image ou file */
    val kind: String,
    val name: String,
    val mime: String,
    val size: Long,
    /** Texto cortado em [PREVIEW_CHARS]; o inteiro vem de [Clip.payload]. */
    val text: String?,
    val ts: Long,
    val pinned: Boolean,
    /** Id do aparelho de onde veio. */
    val origin: String,
)

class NewItem(val kind: String, val name: String, val mime: String, val text: String?, val origin: String)

/** Item pronto para sair: só existe para o que foi copiado neste aparelho. */
class Outgoing(
    val kind: String,
    val name: String,
    val mime: String,
    /** Hora em que foi copiado **neste** aparelho (`copiado_aqui`): é a hora que viaja. */
    val ts: Long,
    val text: String?,
    val blob: ByteArray?,
)

enum class Upsert { INSERTED, BUMPED, UNCHANGED }

/** Minúsculas e sem acento, para a busca. */
fun fold(s: String): String =
    Normalizer.normalize(s.lowercase(), Normalizer.Form.NFD).filter { Character.getType(it) != Character.NON_SPACING_MARK.toInt() }

/**
 * Histórico. O id de um item é o hash do conteúdo. Pode ser chamado de qualquer thread; as escritas
 * são atômicas e podem lançar exceção. [MemoryClipStore] é a referência do comportamento (a mesma do
 * `clip/store.rs` do Rust); as regras de segurança que a implementação não pode afrouxar:
 * - `copiadoAqui` só nasce em [copyHere] e em [touch] com `marca`; [upsert] (recebimento) nunca o altera;
 * - [outgoing] e [inventory] só devolvem item vivo com `copiadoAqui >= desde` e, se a cópia foi só para alguns
 *   aparelhos (`to`), só a eles. Só [copyHere] muda `to`: vale a última cópia, e
 *   copiar sem escolher (`to = null`) libera a todos;
 * - [delete] apaga o conteúdo, zera `copiadoAqui` e `to`, e deixa a lápide (id e data).
 */
interface ClipStore {
    fun setting(k: String): String?

    fun setSetting(k: String, v: String)

    /**
     * Item recebido. Não existe: entra. Apagado: volta só se `ts > deletedAt` (INSERTED, sem
     * `copiadoAqui`). Vivo: se `ts` é maior, muda só `ts` e `origin` (BUMPED).
     */
    fun upsert(id: String, n: NewItem, size: Long, ts: Long, blob: ByteArray?): Upsert

    /**
     * Cópia feita aqui: sempre vence. Vivo: `ts = max(ts, now)`, origem e `copiadoAqui = marca`;
     * novo ou apagado: grava tudo, com `ts = max(now, deletedAt + 1)`.
     */
    fun copyHere(id: String, n: NewItem, size: Long, now: Long, marca: Long, blob: ByteArray?, to: Set<String>? = null)

    /** Item usado de novo: sobe ao topo. Com `marca`, conta como copiado aqui. `false` = não existe. */
    fun touch(id: String, origin: String, now: Long, marca: Long?): Boolean

    /** Conteúdo para enviar a `peer`, só se foi copiado neste aparelho a partir de `desde` e pode ir a ele. */
    fun outgoing(id: String, desde: Long, peer: String): Outgoing?

    /** (id, `copiadoAqui`) do que foi copiado aqui a partir de `desde` e pode ir a `peer`, mais novo primeiro. */
    fun inventory(desde: Long, limit: Int, peer: String): List<Pair<String, Long>>

    /** Maior `copiadoAqui` gravado (0 = nenhum). */
    fun lastCopiedHere(): Long

    /** `max(ts, deletedAt)` do item, vivo ou apagado; `null` = nunca visto. */
    fun hasRow(id: String): Long?

    /** Fixados primeiro, depois do mais novo para o mais antigo. Busca com [fold] em texto e nome. */
    fun history(query: String, kind: String?, limit: Int): List<ClipItem>

    fun get(id: String): ClipItem?

    fun fullText(id: String): String?

    fun blob(id: String): ByteArray?

    fun setPinned(id: String, pinned: Boolean)

    fun delete(id: String, now: Long)

    /** Apaga o que não está fixado; devolve quantos. */
    fun clearUnpinned(now: Long): Int

    /**
     * Retenção: tira os não fixados e as lápides com mais de `days` dias; depois, acima de `maxBytes`
     * de conteúdo (0 = sem teto), os mais antigos não fixados que tenham conteúdo.
     */
    fun purge(now: Long, days: Long, maxBytes: Long): Int
}

/** Histórico em memória (testes) e referência do comportamento. */
/** `deletedAt + 1` (ou 0 se nunca foi apagado) sem estourar o `Long`. */
internal fun afterDeleted(deletedAt: Long?): Long = when {
    deletedAt == null -> 0L
    deletedAt == Long.MAX_VALUE -> deletedAt
    else -> deletedAt + 1
}

class MemoryClipStore : ClipStore {
    private class Row(
        var n: NewItem,
        var size: Long,
        var ts: Long,
        var blob: ByteArray?,
        var copiadoAqui: Long? = null,
        var pinned: Boolean = false,
        /** Hora em que foi apagado; `null` = vivo. */
        var deletedAt: Long? = null,
        /** Só estes aparelhos podem receber; `null` = todos os ligados. */
        var to: Set<String>? = null,
    ) {
        fun goesTo(peer: String) = to?.contains(peer) ?: true
    }

    private val rows = HashMap<String, Row>()
    private val settings = HashMap<String, String>()

    private fun live(id: String): Row? = rows[id]?.takeIf { it.deletedAt == null }

    @Synchronized
    override fun setting(k: String): String? = settings[k]

    @Synchronized
    override fun setSetting(k: String, v: String) {
        settings[k] = v
    }

    @Synchronized
    override fun upsert(id: String, n: NewItem, size: Long, ts: Long, blob: ByteArray?): Upsert {
        val r = rows[id]
        val del = r?.deletedAt
        return when {
            r == null || (del != null && ts > del) -> {
                rows[id] = Row(n, size, ts, blob)
                Upsert.INSERTED
            }
            del == null && ts > r.ts -> {
                r.ts = ts
                r.n = NewItem(r.n.kind, r.n.name, r.n.mime, r.n.text, n.origin)
                Upsert.BUMPED
            }
            else -> Upsert.UNCHANGED
        }
    }

    @Synchronized
    override fun copyHere(id: String, n: NewItem, size: Long, now: Long, marca: Long, blob: ByteArray?, to: Set<String>?) {
        if (touch(id, n.origin, now, marca)) {
            rows.getValue(id).to = to
            return
        }
        val ts = maxOf(now, afterDeleted(rows[id]?.deletedAt))
        rows[id] = Row(n, size, ts, blob, copiadoAqui = marca, to = to)
    }

    @Synchronized
    override fun touch(id: String, origin: String, now: Long, marca: Long?): Boolean {
        val r = live(id) ?: return false
        r.ts = maxOf(r.ts, now)
        r.n = NewItem(r.n.kind, r.n.name, r.n.mime, r.n.text, origin)
        if (marca != null) r.copiadoAqui = marca
        return true
    }

    @Synchronized
    override fun outgoing(id: String, desde: Long, peer: String): Outgoing? {
        val r = live(id)?.takeIf { it.goesTo(peer) } ?: return null
        val at = r.copiadoAqui?.takeIf { it >= desde } ?: return null
        return Outgoing(r.n.kind, r.n.name, r.n.mime, at, r.n.text, r.blob)
    }

    @Synchronized
    override fun inventory(desde: Long, limit: Int, peer: String): List<Pair<String, Long>> = rows.entries
        .mapNotNull { (id, r) -> r.copiadoAqui?.takeIf { r.deletedAt == null && it >= desde && r.goesTo(peer) }?.let { id to it } }
        .sortedByDescending { it.second }
        .take(limit)

    @Synchronized
    override fun lastCopiedHere(): Long = rows.values.maxOfOrNull { it.copiadoAqui ?: 0L } ?: 0L

    @Synchronized
    override fun hasRow(id: String): Long? = rows[id]?.let { maxOf(it.ts, it.deletedAt ?: 0L) }

    private fun view(id: String, r: Row) =
        ClipItem(id, r.n.kind, r.n.name, r.n.mime, r.size, r.n.text?.take(PREVIEW_CHARS), r.ts, r.pinned, r.n.origin)

    @Synchronized
    override fun history(query: String, kind: String?, limit: Int): List<ClipItem> {
        val q = fold(query.trim())
        return rows.entries
            .filter { (_, r) -> r.deletedAt == null && (kind == null || r.n.kind == kind) }
            .filter { (_, r) -> q.isEmpty() || fold("${r.n.text ?: ""} ${r.n.name}").contains(q) }
            .sortedWith(compareByDescending<Map.Entry<String, Row>> { it.value.pinned }.thenByDescending { it.value.ts })
            .take(limit)
            .map { view(it.key, it.value) }
    }

    @Synchronized
    override fun get(id: String): ClipItem? = live(id)?.let { view(id, it) }

    @Synchronized
    override fun fullText(id: String): String? = live(id)?.n?.text

    @Synchronized
    override fun blob(id: String): ByteArray? = live(id)?.blob

    @Synchronized
    override fun setPinned(id: String, pinned: Boolean) {
        live(id)?.pinned = pinned
    }

    @Synchronized
    override fun delete(id: String, now: Long) {
        val r = rows[id] ?: return
        rows[id] = Row(NewItem(r.n.kind, "", "", null, r.n.origin), r.size, r.ts, null, deletedAt = maxOf(now, r.ts))
    }

    @Synchronized
    override fun clearUnpinned(now: Long): Int {
        val ids = rows.filter { (_, r) -> r.deletedAt == null && !r.pinned }.keys.toList()
        ids.forEach { delete(it, now) }
        return ids.size
    }

    @Synchronized
    override fun purge(now: Long, days: Long, maxBytes: Long): Int {
        val cutoff = now - maxOf(days, 1) * DAY_MS
        val before = rows.size
        rows.values.removeAll { r -> r.deletedAt?.let { it < cutoff } ?: (!r.pinned && r.ts < cutoff) }
        var total = rows.values.sumOf { it.blob?.size?.toLong() ?: 0L }
        while (maxBytes in 1 until total) {
            val victim = rows.entries.filter { !it.value.pinned && it.value.blob != null }.minByOrNull { it.value.ts } ?: break
            total -= victim.value.blob?.size ?: 0
            rows.remove(victim.key)
        }
        return before - rows.size
    }
}

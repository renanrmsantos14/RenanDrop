package dev.renandrop.app

import dev.renandrop.protocol.Direction
import dev.renandrop.protocol.TransferState
import dev.renandrop.protocol.clip.ClipItem
import java.time.ZoneId
import java.time.ZonedDateTime
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class ClipListTest {
    private val sp = ZoneId.of("America/Sao_Paulo")
    private fun at(day: Int, hour: Int, minute: Int = 0) = ZonedDateTime.of(2026, 12, day, hour, minute, 0, 0, sp).toInstant().toEpochMilli()
    private val now = at(8, 15)

    private fun clip(id: String, ts: Long, kind: String = "text", text: String? = "texto $id", name: String = "", pinned: Boolean = false, origin: String = "eu") =
        ClipItem(id, kind, name, if (kind == "text") "text/plain" else "application/pdf", 10, text, ts, pinned, origin)

    private fun file(id: String, ts: Long, summary: String = "a.zip") =
        HistoryEntry(id, ts, Direction.RECV, "PC", summary, 1, 1024, TransferState.DONE, null, null)

    private fun list(clips: List<ClipItem>, history: List<HistoryEntry> = emptyList(), filter: ListFilter = ListFilter.ALL, query: String = "", limit: Int = 50) =
        unifiedItems(history, emptyList(), clips, filter, query, limit, now)

    @Test
    fun copiadosEArquivosMisturadosPelaHora() {
        val u = list(listOf(clip("a", at(8, 14)), clip("b", at(8, 12))), listOf(file("f", at(8, 13))))
        assertEquals(listOf("d:Hoje:0", "c:a", "h:f", "c:b"), u.items.map { it.key })
        assertFalse(u.more)
    }

    @Test
    fun fixadosVemPrimeiroComCabecalhoProprio() {
        val u = list(listOf(clip("p", at(7, 9), pinned = true), clip("a", at(8, 14))))
        assertEquals(listOf("d:Fixados:0", "c:p", "d:Hoje:0", "c:a"), u.items.map { it.key })
    }

    @Test
    fun filtroCopiadosTiraOsArquivosEArquivosTiraOTexto() {
        val clips = listOf(clip("t", at(8, 14)), clip("f", at(8, 13), kind = "file", text = null, name = "x.pdf"))
        val hist = listOf(file("h", at(8, 12)))
        assertEquals(listOf("c:t", "c:f"), list(clips, hist, ListFilter.COPIED).items.filterIsInstance<Recent.Clip>().map { it.key })
        assertTrue(list(clips, hist, ListFilter.COPIED).items.none { it is Recent.Past })
        val files = list(clips, hist, ListFilter.FILES).items.filter { it !is Recent.Day }.map { it.key }
        assertEquals(listOf("c:f", "h:h"), files)
    }

    @Test
    fun buscaIgnoraAcentoEMaiusculaNosArquivos() {
        val u = list(emptyList(), listOf(file("a", at(8, 10), "Relatório.pdf"), file("b", at(8, 9), "foto.png")), query = "RELATORIO")
        assertEquals(listOf("d:Hoje:0", "h:a"), u.items.map { it.key })
    }

    @Test
    fun paginaEAvisaQueTemMais() {
        val clips = (1..5).map { clip("c$it", at(8, 14, it)) }
        val u = list(clips, limit = 3)
        assertEquals(3, u.items.count { it is Recent.Clip })
        assertTrue(u.more)
    }

    @Test
    fun trechoEOrigemNaLinha() {
        assertEquals("a b c", clipTitle(clip("x", 0, text = "  a\n b\t c  ")))
        assertEquals("(vazio)", clipTitle(clip("x", 0, text = "   ")))
        assertEquals("Fixado · Este aparelho · 12:00", clipLine(clip("x", at(8, 12), pinned = true), "Este aparelho"))
        assertEquals("PC · 12:00 · 10 B", clipLine(clip("x", at(8, 12), kind = "file", text = null, name = "a.pdf"), "PC"))
    }
}

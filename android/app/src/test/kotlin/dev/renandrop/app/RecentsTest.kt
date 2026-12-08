package dev.renandrop.app

import dev.renandrop.protocol.Direction
import dev.renandrop.protocol.TransferState
import java.time.ZoneId
import java.time.ZonedDateTime
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class RecentsTest {
    private val sp = ZoneId.of("America/Sao_Paulo")
    private fun at(day: Int, hour: Int, minute: Int = 0, year: Int = 2026) =
        ZonedDateTime.of(year, 12, day, hour, minute, 0, 0, sp).toInstant().toEpochMilli()

    private val now = at(8, 15)

    private fun entry(id: String, ts: Long, dir: Direction = Direction.SEND, state: TransferState = TransferState.DONE, summary: String = "a.zip", peer: String = "PC") =
        HistoryEntry(id, ts, dir, peer, summary, 1, 1024, state, null, null)

    private fun group(history: List<HistoryEntry>): List<Recent> = recentItems(history, emptyList(), now)

    @Test
    fun diaViraHojeOntemOuData() {
        assertEquals("Hoje", Format.dayLabel(at(8, 0, 1), now))
        assertEquals("Ontem", Format.dayLabel(at(7, 23, 59), now))
        assertEquals("06/12", Format.dayLabel(at(6, 10), now))
        assertEquals("08/12/2025", Format.dayLabel(at(8, 10, year = 2025), now))
        assertEquals("10:12", Format.time(at(8, 10, 12)))
    }

    @Test
    fun cabecalhoPorDia() {
        val items = group(listOf(entry("a", at(8, 10), Direction.RECV), entry("b", at(7, 10), Direction.RECV), entry("c", at(7, 9), Direction.RECV)))
        assertEquals(listOf("d:Hoje:0", "h:a", "d:Ontem:0", "h:b", "h:c"), items.map { it.key })
    }

    @Test
    fun enviosIguaisSeguidosViramUmCartao() {
        val items = group(listOf(entry("c", at(8, 12)), entry("b", at(8, 11)), entry("a", at(8, 10))))
        val card = items[1] as Recent.Past
        assertEquals(2, items.size)
        assertEquals(3, card.times)
        // Mostra a hora do mais recente e guarda a chave do mais antigo (não muda quando chega outra repetição).
        assertEquals("c", card.e.id)
        assertEquals("h:a", card.key)
        assertEquals("↑ Enviado para PC · 3 vezes · 1,0 KB · 12:00", pastLine(card.e, card.times))
    }

    @Test
    fun naoSomaOQueEDiferente() {
        fun cards(l: List<HistoryEntry>) = group(l).count { it is Recent.Past }
        assertEquals(2, cards(listOf(entry("b", at(8, 11)), entry("a", at(8, 10), summary = "outro.zip"))))
        assertEquals(2, cards(listOf(entry("b", at(8, 11)), entry("a", at(8, 10), peer = "Pixel"))))
        assertEquals(2, cards(listOf(entry("b", at(8, 11), Direction.RECV), entry("a", at(8, 10), Direction.RECV))))
        assertEquals(2, cards(listOf(entry("b", at(8, 11)), entry("a", at(8, 10), state = TransferState.FAILED))))
        assertEquals(2, cards(listOf(entry("b", at(8, 1)), entry("a", at(7, 23))))) // dias diferentes
        // Intercalado com outro item: não é mais "seguido".
        assertEquals(3, cards(listOf(entry("c", at(8, 12)), entry("b", at(8, 11), Direction.RECV), entry("a", at(8, 10)))))
    }

    @Test
    fun cabecalhoRepetidoNaoRepeteChave() {
        // Relógio que andou para trás: "Hoje" aparece duas vezes e a lista não pode ter chave duplicada.
        val keys = group(listOf(entry("a", at(8, 10), Direction.RECV), entry("b", at(7, 10), Direction.RECV), entry("c", at(8, 9), Direction.RECV))).map { it.key }
        assertEquals(keys.size, keys.toSet().size)
    }

    @Test
    fun tipoDoArquivo() {
        assertEquals(FileKind.DOC, fileKind("Contrato assinado.pdf", 1))
        assertEquals(FileKind.IMAGE, fileKind("foto.JPEG", 1))
        assertEquals(FileKind.MANY, fileKind("IMG_2041.jpg e mais 4", 5))
        assertEquals(FileKind.ARCHIVE, fileKind("Fotos da viagem.zip", 1))
        assertEquals(FileKind.VIDEO, fileKind("clipe.mp4", 1))
        assertEquals(FileKind.AUDIO, fileKind("audio.opus", 1))
        assertEquals(FileKind.OTHER, fileKind("Fotos", 1))
        assertEquals(FileKind.OTHER, fileKind(".bashrc", 1))
        // O tipo MIME guardado no recebimento vale mais que o nome.
        assertEquals(FileKind.IMAGE, fileKind("sem extensao", 1, "image/png"))
        assertEquals(FileKind.DOC, fileKind("relatorio.pdf", 1, "application/pdf"))
    }

    @Test
    fun falhaEmPortugues() {
        fun reason(state: TransferState, error: String?, dir: Direction = Direction.SEND) = failureOf(dir, "PC", state, error).reason
        assertEquals("Não chegou em PC", failureOf(Direction.SEND, "PC", TransferState.FAILED, "x").title)
        assertEquals("Não foi recebido de PC", failureOf(Direction.RECV, "PC", TransferState.FAILED, "x").title)
        assertEquals("PC não respondeu. Veja se está ligado e na mesma rede.", reason(TransferState.FAILED, "falha de rede: Connection timed out"))
        assertEquals("PC não respondeu. Veja se está ligado e na mesma rede.", reason(TransferState.FAILED, "o remetente desconectou antes do início", Direction.RECV))
        assertEquals("PC recusou o envio.", reason(TransferState.DECLINED, "recusado"))
        assertEquals("A transferência foi cancelada.", reason(TransferState.CANCELLED, "cancelado"))
        assertTrue(reason(TransferState.FAILED, "erro no destino: No space left on device").startsWith("Faltou espaço"))
        assertTrue(reason(TransferState.FAILED, "aparelho não está mais pareado").startsWith("Os aparelhos não estão mais pareados"))
        assertTrue(reason(TransferState.FAILED, "o outro aparelho não reconhece este (pareie de novo)").startsWith("Os aparelhos não estão mais pareados"))
        assertEquals("Algo deu errado no caminho. Tente de novo.", reason(TransferState.FAILED, null))
        val notSaved = failureOf(Direction.RECV, "PC", TransferState.FAILED, "Recebido, mas não foi possível salvar: EACCES")
        assertEquals("Chegou de PC, mas não foi salvo", notSaved.title)
        assertTrue(notSaved.reason.contains("Ajustes"))
    }

    @Test
    fun historicoDeExemploCobreOsCasosDaProva() {
        val items = group(sampleHistory(now))
        assertEquals(listOf("Hoje", "Ontem"), items.filterIsInstance<Recent.Day>().map { it.label })
        val cards = items.filterIsInstance<Recent.Past>()
        assertEquals(listOf(1, 1, 3, 1, 1), cards.map { it.times })
        assertEquals(TransferState.FAILED, cards[3].e.state)
        assertEquals(FileKind.IMAGE, fileKind(cards[0].e.summary, cards[0].e.files, cards[0].e.saved?.openMime))
        assertEquals("↓ Recebido de BETINHOS-RENAN · 2,4 MB · 14:55 · Downloads/RenanDrop", pastLine(cards[1].e))
    }
}

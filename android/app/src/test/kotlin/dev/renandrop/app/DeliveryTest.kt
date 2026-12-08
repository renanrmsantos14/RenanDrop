package dev.renandrop.app

import dev.renandrop.protocol.Direction
import dev.renandrop.protocol.Route
import dev.renandrop.protocol.TransferInfo
import dev.renandrop.protocol.TransferState
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class DeliveryTest {
    private fun t(
        state: TransferState,
        id: String = "s1",
        peer: String = "BETINHOS-RENAN",
        bytes: Long = 0,
        total: Long = 100,
        error: String? = null,
        dir: Direction = Direction.SEND,
    ) = TransferInfo(id, dir, "p-$peer", peer, state, "print.png", 1, bytes, total, 0.0, error, null, 0, Route.LAN)

    @Test
    fun envioConcluidoApareceComoEntregue() {
        assertEquals("Entregue", stateLabel(t(TransferState.DONE)))
        assertEquals("Concluído", stateLabel(t(TransferState.DONE, dir = Direction.RECV)))
        assertEquals("Tentando de novo", stateLabel(t(TransferState.RETRYING)))
    }

    @Test
    fun acompanhaAteAEntrega() {
        val ids = listOf("s1")
        assertEquals("Preparando o envio…", deliveryOf(ids, emptyList()).title)
        assertEquals("Conectando a BETINHOS-RENAN…", deliveryOf(ids, listOf(t(TransferState.QUEUED))).title)
        assertEquals("Aguardando BETINHOS-RENAN aceitar", deliveryOf(ids, listOf(t(TransferState.WAITING))).title)
        val sending = deliveryOf(ids, listOf(t(TransferState.SENDING, bytes = 40)))
        assertEquals("Enviando para BETINHOS-RENAN", sending.title)
        assertEquals(40, sending.percent)
        val done = deliveryOf(ids, listOf(t(TransferState.DONE, bytes = 100)))
        assertEquals(Delivery.Phase.DELIVERED, done.phase)
        assertEquals("Entregue para BETINHOS-RENAN", done.title)
    }

    @Test
    fun tentandoDeNovoDizOMotivo() {
        val d = deliveryOf(listOf("s1"), listOf(t(TransferState.RETRYING, error = "conexão recusada")))
        assertEquals(Delivery.Phase.ACTIVE, d.phase)
        assertEquals("conexão recusada · Continua sozinho até BETINHOS-RENAN responder", d.detail)
    }

    @Test
    fun soEntregueQuandoTodosOsAparelhosConfirmam() {
        val ids = listOf("a", "b")
        val half = deliveryOf(ids, listOf(t(TransferState.DONE, "a", "PC"), t(TransferState.SENDING, "b", "Poco")))
        assertEquals("Enviando para Poco", half.title)
        val all = deliveryOf(ids, listOf(t(TransferState.DONE, "a", "PC"), t(TransferState.DONE, "b", "Poco")))
        assertEquals("Entregue para PC, Poco", all.title)
        val bad = deliveryOf(ids, listOf(t(TransferState.DONE, "a", "PC"), t(TransferState.FAILED, "b", "Poco", error = "fora da rede")))
        assertEquals(Delivery.Phase.FAILED, bad.phase)
        assertEquals("Não foi entregue para Poco", bad.title)
        assertEquals("fora da rede", bad.detail)
        assertEquals("Poco recusou o envio", deliveryOf(listOf("b"), listOf(t(TransferState.DECLINED, "b", "Poco"))).title)
    }

    @Test
    fun avisaUmaVezSoEIgnoraEnvioQueSumiu() {
        val w = DeliveryWatch()
        w.track(listOf("s1"))
        w.track(listOf("s2"))
        assertTrue(w.finished(emptyList()).isEmpty())
        assertTrue(w.finished(listOf(t(TransferState.SENDING), t(TransferState.SENDING, "s2"))).isEmpty())
        val out = w.finished(listOf(t(TransferState.DONE), t(TransferState.SENDING, "s2")))
        assertEquals(listOf("Entregue para BETINHOS-RENAN"), out.map { it.title })
        assertTrue(w.finished(listOf(t(TransferState.DONE), t(TransferState.SENDING, "s2"))).isEmpty())
        // s2 foi reenviado (id novo): some sem aviso.
        assertTrue(w.finished(emptyList()).isEmpty())
        assertTrue(w.finished(listOf(t(TransferState.DONE, "s2"))).isEmpty())
    }
}

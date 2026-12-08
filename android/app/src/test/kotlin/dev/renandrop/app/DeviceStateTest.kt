package dev.renandrop.app

import dev.renandrop.protocol.Direction
import dev.renandrop.protocol.Route
import dev.renandrop.protocol.TransferInfo
import dev.renandrop.protocol.TransferState
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class DeviceStateTest {
    private fun peer(paired: Boolean = true, online: Boolean = true) =
        PeerRow("p1", "PC Casa", paired, online, if (online) Route.LAN else null, null, false, null)

    private fun moving(dir: Direction, bytes: Long, total: Long) =
        TransferInfo("t1", dir, "p1", "PC Casa", TransferState.SENDING, "foto.jpg", 1, bytes, total, 0.0, null, null, 0, Route.LAN)

    @Test
    fun estadoDoCartaoDoAparelho() {
        assertEquals("Pronto", deviceState(peer(), null))
        assertEquals("Fora da rede", deviceState(peer(online = false), null))
        assertEquals("Toque para parear", deviceState(peer(paired = false), null))
        assertEquals("Enviando 42%", deviceState(peer(), moving(Direction.SEND, 42, 100)))
        assertEquals("Recebendo 50%", deviceState(peer(), moving(Direction.RECV, 50, 100)))
    }

    @Test
    fun iconeDeCelularPeloNome() {
        assertTrue(isPhoneName("Pixel do Renan"))
        assertFalse(isPhoneName("PC Casa"))
    }
}

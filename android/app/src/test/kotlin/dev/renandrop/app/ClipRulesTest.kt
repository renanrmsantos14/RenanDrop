package dev.renandrop.app

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class ClipRulesTest {
    @Test
    fun nomeNuncaViraCaminho() {
        assertEquals("c.txt", cleanClipName("a/b/c.txt"))
        assertEquals("x.png", cleanClipName("..\\..\\x.png"))
        assertEquals("arquivo", cleanClipName("../.."))
        assertEquals("arquivo", cleanClipName(".."))
        assertEquals("arquivo", cleanClipName(null))
        assertEquals("arquivo", cleanClipName("   "))
        assertEquals("a_b_c.txt", cleanClipName("a:b*c.txt"))
        assertEquals("a_b", cleanClipName("a\u0000b"))
        assertEquals("nome com espaço.pdf", cleanClipName("nome com espaço.pdf"))
        assertEquals("arquivo", cleanClipName("arquivo."))
    }

    @Test
    fun nomeLongoPreservaAExtensao() {
        val n = cleanClipName("a".repeat(300) + ".jpg")
        assertEquals(120, n.length)
        assertTrue(n.endsWith(".jpg"))
        // Sem extensão aproveitável: só corta.
        assertEquals(120, cleanClipName("b".repeat(300)).length)
    }

    @Test
    fun soConteudoDeOutroApp() {
        assertTrue(uriAllowed("content", "com.android.providers.media.documents", "dev.renandrop.app"))
        assertFalse(uriAllowed("file", null, "dev.renandrop.app"))
        assertFalse(uriAllowed("http", "exemplo.com", "dev.renandrop.app"))
        assertFalse(uriAllowed("content", "dev.renandrop.app.files", "dev.renandrop.app"))
        assertFalse(uriAllowed("content", null, "dev.renandrop.app"))
        // Com usuário na frente: é o mesmo provedor do app.
        assertFalse(uriAllowed("content", "0@dev.renandrop.app.files", "dev.renandrop.app"))
        assertFalse(uriAllowed("content", "x@y@dev.renandrop.app.files", "dev.renandrop.app"))
        assertTrue(uriAllowed("content", "dev.renandrop.app.files@outro.provedor", "dev.renandrop.app"))
        assertFalse(uriAllowed(null, "x", "dev.renandrop.app"))
    }

    @Test
    fun tipoDoConteudo() {
        assertEquals(IntakeKind.PNG, intakeKind("image/png", "a.png", 10))
        assertEquals(IntakeKind.PNG, intakeKind("IMAGE/PNG", "a.png", 10))
        assertEquals(IntakeKind.IMAGE, intakeKind("image/jpeg", "a.jpg", 10))
        assertEquals(IntakeKind.TEXT, intakeKind("text/plain", "arquivo", 10))
        assertEquals(IntakeKind.TEXT, intakeKind("text/plain", "nota.txt", 10))
        assertEquals(IntakeKind.FILE, intakeKind("text/csv", "dados.csv", 10))
        assertEquals(IntakeKind.FILE, intakeKind("text/plain", "nota.txt", (1 shl 20) + 1))
        assertEquals(IntakeKind.FILE, intakeKind("application/pdf", "a.pdf", 10))
    }

    @Test
    fun fotoGrandeNaoEDecodificada() {
        assertTrue(worthConverting(1000, 1000, 10 * 1024 * 1024))
        assertFalse(worthConverting(4000, 3000, 10 * 1024 * 1024))
        // O teto do aparelho menor vale.
        assertFalse(worthConverting(1000, 1000, 1024 * 1024))
        assertFalse(worthConverting(0, 100, 10 * 1024 * 1024))
        // Dimensão enorme não estoura a conta.
        assertFalse(worthConverting(Int.MAX_VALUE, Int.MAX_VALUE, 10 * 1024 * 1024))
    }

    @Test
    fun retornoDoEnvio() {
        assertEquals("Para 1 aparelho", sendOutcome(1, 1, 1, false, null).sub)
        assertEquals("Para 2 aparelhos", sendOutcome(1, 2, 2, false, null).sub)
        assertEquals(ClipOutcome.SENT, sendOutcome(2, 1, 1, false, null).outcome)
        val sem = sendOutcome(1, 0, 0, false, null)
        assertEquals(ClipOutcome.SAVED, sem.outcome)
        assertEquals("Nenhum aparelho com a área de transferência ligada", sem.sub)
        assertEquals("Vai quando houver aparelho conectado", sendOutcome(1, 0, 2, false, null).sub)
        assertEquals("Em pausa", sendOutcome(0, 0, 1, true, null).title)
        val erro = sendOutcome(0, 1, 1, false, "Grande demais")
        assertEquals(ClipOutcome.ERROR, erro.outcome)
        assertEquals("Grande demais", erro.sub)
        assertEquals("Nada para enviar", sendOutcome(0, 1, 1, false, null).title)
    }
}

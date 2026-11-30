package dev.renandrop.app

import dev.renandrop.protocol.RemoteEntry
import dev.renandrop.protocol.RemoteRefused
import java.io.IOException
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class RemotePathTest {
    private fun e(name: String, dir: Boolean = false) = RemoteEntry(name, dir, 1, 0)

    @Test
    fun caminhoSobeEDesce() {
        assertEquals("Fotos", RemotePath.child("", "Fotos"))
        assertEquals("Fotos/2024", RemotePath.child("Fotos", "2024"))
        assertEquals("Fotos", RemotePath.parent("Fotos/2024"))
        assertEquals("", RemotePath.parent("Fotos"))
        assertEquals("PastaDeTeste", RemotePath.crumb("PastaDeTeste", ""))
        assertEquals("PastaDeTeste › Fotos › 2024", RemotePath.crumb("PastaDeTeste", "Fotos/2024"))
    }

    @Test
    fun buscaIgnoraMaiusculasEAcentos() {
        val all = listOf(e("Ação.pdf"), e("Fotos", true), e("relatório final.txt"), e("praia.bin"))
        val names = { q: String -> RemotePath.filter(all, q) { it.name }.map { it.name } }
        assertEquals(listOf("Ação.pdf"), names("acao"))
        assertEquals(listOf("relatório final.txt"), names("  RELATORIO "))
        assertEquals(all.map { it.name }, names(""))
        assertEquals(emptyList(), names("zzz"))
    }

    @Test
    fun mensagensDeErro() {
        assertTrue(RemotePath.error(RemoteRefused(RemotePath.NO_ACCESS)).contains("Pode navegar nas pastas liberadas"))
        assertEquals("Fora da pasta liberada.", RemotePath.error(RemoteRefused("fora da pasta liberada")))
        assertTrue(RemotePath.error(IOException("Connection refused")).startsWith("O PC não respondeu"))
    }
}

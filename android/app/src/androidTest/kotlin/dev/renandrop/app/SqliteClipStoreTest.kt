package dev.renandrop.app

import android.database.sqlite.SQLiteDatabase
import androidx.test.platform.app.InstrumentationRegistry
import dev.renandrop.protocol.clip.NewItem
import dev.renandrop.protocol.clip.Upsert
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.io.File

/** O contrato do [dev.renandrop.protocol.clip.MemoryClipStore] rodando no SQLite de verdade (emulador). */
class SqliteClipStoreTest {
    private lateinit var dir: File
    private lateinit var s: SqliteClipStore
    private val day = 86_400_000L

    private fun text(t: String, origin: String = "eu") = NewItem("text", "", "text/plain", t, origin)
    private fun file(n: String, origin: String = "eu") = NewItem("file", n, "application/pdf", null, origin)

    @Before
    fun setUp() {
        val ctx = InstrumentationRegistry.getInstrumentation().targetContext
        dir = File(ctx.cacheDir, "clip-test-${System.nanoTime()}")
        s = SqliteClipStore(ctx, dir)
    }

    @After
    fun tearDown() {
        dir.deleteRecursively()
    }

    @Test
    fun comecaVazio() {
        assertTrue(s.history("", null, 50).isEmpty())
        assertEquals(0L, s.lastCopiedHere())
        assertNull(s.hasRow("a"))
        assertNull(s.setting("x"))
        s.setSetting("x", "1")
        s.setSetting("x", "2")
        assertEquals("2", s.setting("x"))
    }

    @Test
    fun recebimentoNuncaMarcaCopiadoAqui() {
        assertEquals(Upsert.INSERTED, s.upsert("a", text("oi"), 2, 100, null))
        assertNull(s.outgoing("a", 0, "p"))
        assertTrue(s.inventory(0, 10, "p").isEmpty())
        assertEquals(Upsert.UNCHANGED, s.upsert("a", text("oi"), 2, 100, null))
        assertEquals(Upsert.UNCHANGED, s.upsert("a", text("oi"), 2, 50, null))
        assertEquals(Upsert.BUMPED, s.upsert("a", text("oi", "outro"), 2, 200, null))
        assertEquals(200L, s.get("a")!!.ts)
        assertEquals("outro", s.get("a")!!.origin)
        assertNull(s.outgoing("a", 0, "p"))
    }

    @Test
    fun copiaSoParaOsEscolhidos() {
        s.copyHere("a", text("um"), 2, 1000, 5, null, setOf("q", "r"))
        s.copyHere("b", text("dois"), 4, 1001, 9, null)
        assertNull(s.outgoing("a", 0, "p"))
        assertNotNull(s.outgoing("a", 0, "r"))
        assertEquals(listOf("b" to 9L), s.inventory(0, 10, "p"))
        assertEquals(listOf("b" to 9L, "a" to 5L), s.inventory(0, 10, "q"))
        // Usar de novo na lista não abre para os outros.
        s.touch("a", "eu", 1002, 10)
        assertNull(s.outgoing("a", 0, "p"))
        s.copyHere("a", text("um"), 2, 1003, 11, null, setOf("p"))
        assertNull(s.outgoing("a", 0, "q"))
        assertNotNull(s.outgoing("a", 0, "p"))
        s.delete("a", 2000)
        s.copyHere("a", text("um"), 2, 3000, 13, null)
        assertNotNull(s.outgoing("a", 0, "q"))
    }

    /** Quem já tem a 0.0.20 instalada: o banco antigo ganha a coluna e o que foi copiado segue indo a todos. */
    @Test
    fun bancoDaVersaoAnterior() {
        val ctx = InstrumentationRegistry.getInstrumentation().targetContext
        val old = File(dir, "antigo").apply { mkdirs() }
        SQLiteDatabase.openOrCreateDatabase(File(old, "historico.db"), null).use {
            it.execSQL(
                "CREATE TABLE items(id TEXT PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL, mime TEXT NOT NULL, " +
                    "size INTEGER NOT NULL, text TEXT, search TEXT NOT NULL, ts INTEGER NOT NULL, " +
                    "pinned INTEGER NOT NULL DEFAULT 0, deleted_at INTEGER, copiado_aqui INTEGER, " +
                    "blob_size INTEGER NOT NULL DEFAULT 0, origin TEXT NOT NULL)",
            )
            it.execSQL("CREATE TABLE settings(k TEXT PRIMARY KEY, v TEXT NOT NULL)")
            it.execSQL("INSERT INTO items VALUES('a', 'text', '', 'text/plain', 2, 'um', 'um', 1000, 0, NULL, 5, 0, 'eu')")
            it.version = 1
        }
        val s = SqliteClipStore(ctx, old)
        assertNotNull(s.outgoing("a", 0, "p"))
        s.copyHere("a", text("um"), 2, 1001, 6, null, setOf("q"))
        assertNull(s.outgoing("a", 0, "p"))
    }

    @Test
    fun copiaAquiVaiSoDepoisDoDesde() {
        s.copyHere("a", text("um"), 2, 1000, 5, null)
        s.copyHere("b", text("dois"), 4, 1001, 9, null)
        assertEquals(9L, s.lastCopiedHere())
        assertEquals(listOf("b" to 9L, "a" to 5L), s.inventory(0, 10, "p"))
        assertEquals(listOf("b" to 9L), s.inventory(6, 10, "p"))
        assertEquals(1, s.inventory(0, 1, "p").size)
        assertNull(s.outgoing("a", 6, "p"))
        val o = s.outgoing("a", 5, "p")!!
        assertEquals(5L, o.ts)
        assertEquals("um", o.text)
    }

    @Test
    fun copiarDeNovoSobeEMarcaSemMexerNoConteudo() {
        s.copyHere("a", text("um"), 2, 1000, 5, null)
        s.copyHere("a", text("um", "ele"), 2, 900, 8, null)
        val i = s.get("a")!!
        assertEquals(1000L, i.ts)
        assertEquals("ele", i.origin)
        assertEquals(8L, s.outgoing("a", 0, "p")!!.ts)
        assertEquals(1, s.history("", null, 10).size)
    }

    @Test
    fun touchSemMarcaNaoViraCopiadoAqui() {
        s.upsert("a", text("oi"), 2, 100, null)
        assertTrue(s.touch("a", "eu", 500, null))
        assertEquals(500L, s.get("a")!!.ts)
        assertNull(s.outgoing("a", 0, "p"))
        assertTrue(s.touch("a", "eu", 600, 7))
        assertEquals(7L, s.outgoing("a", 0, "p")!!.ts)
        assertFalse(s.touch("nao-existe", "eu", 1, null))
    }

    @Test
    fun conteudoBinarioVoltaIgual() {
        val bytes = ByteArray(300_000) { (it % 251).toByte() }
        s.copyHere("f", file("rel.pdf"), bytes.size.toLong(), 10, 3, bytes)
        assertArrayEquals(bytes, s.blob("f"))
        assertArrayEquals(bytes, s.outgoing("f", 0, "p")!!.blob)
        assertNull(s.fullText("f"))
        val i = s.get("f")!!
        assertEquals("rel.pdf", i.name)
        assertEquals(bytes.size.toLong(), i.size)
    }

    @Test
    fun apagarDeixaLapideEZeraTudo() {
        s.copyHere("a", text("segredo"), 7, 1000, 5, null)
        s.setPinned("a", true)
        s.delete("a", 2000)
        assertNull(s.get("a"))
        assertNull(s.fullText("a"))
        assertNull(s.outgoing("a", 0, "p"))
        assertTrue(s.inventory(0, 10, "p").isEmpty())
        assertEquals(2000L, s.hasRow("a"))
        assertTrue(s.history("", null, 10).isEmpty())
        // Item mais velho que a lápide não volta; mais novo volta, sem fixar e sem copiado_aqui.
        assertEquals(Upsert.UNCHANGED, s.upsert("a", text("segredo"), 7, 1500, null))
        assertEquals(Upsert.INSERTED, s.upsert("a", text("segredo"), 7, 2500, null))
        assertFalse(s.get("a")!!.pinned)
        assertNull(s.outgoing("a", 0, "p"))
    }

    @Test
    fun copiarDeNovoUmApagadoGanhaDaLapide() {
        s.copyHere("a", text("x"), 1, 1000, 5, null)
        s.delete("a", 5000)
        s.copyHere("a", text("x"), 1, 3000, 9, null)
        assertEquals(5001L, s.get("a")!!.ts)
        assertEquals(9L, s.outgoing("a", 0, "p")!!.ts)
    }

    @Test
    fun apagarRemoveOArquivoDoConteudo() {
        val b = ByteArray(10) { 1 }
        s.copyHere("f", file("a.bin"), 10, 1, 1, b)
        assertEquals(1, File(dir, "blobs").listFiles()!!.size)
        s.delete("f", 10)
        assertEquals(0, File(dir, "blobs").listFiles()!!.size)
        assertNull(s.blob("f"))
    }

    @Test
    fun buscaSemAcentoNemMaiusculaEFiltros() {
        s.copyHere("a", text("Reunião de AÇÃO"), 5, 100, 1, null)
        s.copyHere("b", file("Relatório Final.pdf"), 3, 200, 2, byteArrayOf(1, 2, 3))
        s.copyHere("c", text("100% verdade_"), 5, 300, 3, null)
        assertEquals(listOf("a"), s.history("acao", null, 10).map { it.id })
        assertEquals(listOf("b"), s.history("RELATORIO", null, 10).map { it.id })
        assertEquals(listOf("c"), s.history("100%", null, 10).map { it.id })
        assertEquals(listOf("c"), s.history("e_", null, 10).map { it.id })
        assertEquals(listOf("c", "a"), s.history("", "text", 10).map { it.id })
        assertEquals(listOf("b"), s.history("", "file", 10).map { it.id })
        assertTrue(s.history("zzz", null, 10).isEmpty())
    }

    @Test
    fun fixadosPrimeiroDepoisDoMaisNovo() {
        s.copyHere("a", text("a"), 1, 100, 1, null)
        s.copyHere("b", text("b"), 1, 200, 2, null)
        s.copyHere("c", text("c"), 1, 300, 3, null)
        s.setPinned("a", true)
        assertEquals(listOf("a", "c", "b"), s.history("", null, 10).map { it.id })
        assertEquals(listOf("a", "c"), s.history("", null, 2).map { it.id })
    }

    @Test
    fun previaDoTextoCortaEmDoisMilEOTextoInteiroSegue() {
        val long = "x".repeat(5000)
        s.copyHere("a", text(long), 5000, 1, 1, null)
        assertEquals(2000, s.get("a")!!.text!!.length)
        assertEquals(5000, s.fullText("a")!!.length)
        assertEquals(5000, s.outgoing("a", 0, "p")!!.text!!.length)
    }

    @Test
    fun limparPoupaFixados() {
        s.copyHere("a", text("a"), 1, 100, 1, null)
        s.copyHere("b", text("b"), 1, 200, 2, null)
        s.setPinned("a", true)
        assertEquals(1, s.clearUnpinned(1000))
        assertNotNull(s.get("a"))
        assertNull(s.get("b"))
        assertEquals(1000L, s.hasRow("b"))
        assertEquals(0, s.clearUnpinned(1001))
    }

    @Test
    fun retencaoTiraVelhosELapidesMasNaoFixados() {
        val now = 100 * day
        s.copyHere("velho", text("v"), 1, now - 10 * day, 1, null)
        s.copyHere("fixado", text("f"), 1, now - 10 * day, 2, null)
        s.setPinned("fixado", true)
        s.copyHere("novo", text("n"), 1, now - day, 3, null)
        s.copyHere("lapide-velha", text("l"), 1, now - 20 * day, 4, null)
        s.delete("lapide-velha", now - 9 * day)
        s.copyHere("lapide-nova", text("m"), 1, now - 2 * day, 5, null)
        s.delete("lapide-nova", now - day)
        val n = s.purge(now, 7, 0)
        assertEquals(2, n)
        assertNull(s.hasRow("velho"))
        assertNull(s.hasRow("lapide-velha"))
        assertNotNull(s.get("fixado"))
        assertNotNull(s.get("novo"))
        assertEquals(now - day, s.hasRow("lapide-nova"))
    }

    @Test
    fun tetoDeEspacoTiraOsMaisAntigosNaoFixados() {
        val now = 10 * day
        fun add(id: String, ts: Long, size: Int) = s.copyHere(id, file("$id.bin"), size.toLong(), ts, ts, ByteArray(size) { 7 })
        add("a", now - 400, 400)
        add("b", now - 300, 400)
        add("c", now - 200, 400)
        add("d", now - 100, 400)
        s.setPinned("a", true)
        s.copyHere("t", text("texto"), 5, now - 500, 1, null)
        assertEquals(2, s.purge(now, 7, 1000))
        assertNotNull(s.get("a"))
        assertNull(s.get("b"))
        assertNull(s.get("c"))
        assertNotNull(s.get("d"))
        assertNotNull(s.get("t"))
        assertEquals(2, File(dir, "blobs").listFiles()!!.size)
    }

    @Test
    fun conteudoOrfaoELimpoNaRetencao() {
        File(dir, "blobs").mkdirs()
        File(dir, "blobs/orfao").writeBytes(byteArrayOf(1))
        File(dir, "blobs/x.tmp").writeBytes(byteArrayOf(1))
        s.purge(1000 * day, 7, 0)
        assertEquals(0, File(dir, "blobs").listFiles()!!.size)
    }

    @Test
    fun sobreviveAReaberturaDoBanco() {
        val ctx = InstrumentationRegistry.getInstrumentation().targetContext
        s.copyHere("a", text("fica"), 4, 100, 6, null)
        s.setSetting("k", "v")
        val again = SqliteClipStore(ctx, dir)
        assertEquals("fica", again.fullText("a"))
        assertEquals("v", again.setting("k"))
        assertEquals(6L, again.lastCopiedHere())
    }
}

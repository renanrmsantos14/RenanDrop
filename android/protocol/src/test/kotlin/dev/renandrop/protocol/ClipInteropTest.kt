package dev.renandrop.protocol

import dev.renandrop.protocol.clip.ClipEvent
import dev.renandrop.protocol.clip.LocalCopy
import dev.renandrop.protocol.clip.Payload
import java.io.File
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

/** Área de transferência entre o nó Kotlin e o núcleo Rust (`renandrop-cli`, comandos `clip-*`). */
class ClipInteropTest {
    private fun rust(tmp: File, clip: Boolean, port: Int = freePort()) =
        RustCli("Rust", File(tmp, "rust-perfil"), File(tmp, "rust-recebidos"), port, clip)

    private fun meet(k: ClipNode, r: RustCli) {
        k.node.setAddresses(r.id, listOf(r.addr))
        r.cmd("addr ${k.id} $LOOPBACK:${k.node.port}")
    }

    private fun run(name: String, kClip: Boolean = true, rClip: Boolean = true, f: (File, ClipNode, RustCli) -> Unit) =
        withTmp(name) { tmp ->
            ClipNode("Kotlin", tmp, open = kClip).use { k ->
                rust(tmp, rClip).use { r ->
                    k.node.pair(listOf(r.addr))
                    val p = k.ev.await<NodeEvent.PairPrompt>()
                    r.await(20_000, "pair_prompt") { it["type"] == "pair_prompt" }
                    k.node.confirmPair(p.reqId, true)
                    r.cmd("yes")
                    assertTrue(k.ev.await<NodeEvent.PairDone>().ok)
                    r.await(20_000, "pair_done") { it["type"] == "pair_done" && it["ok"] == true }
                    meet(k, r)
                    f(tmp, k, r)
                }
            }
        }

    private fun rConnected(k: ClipNode, r: RustCli): Boolean =
        r.ask("clip-status", "clip_status").list("devices").any { it.obj().let { d -> d["id"] == k.id && d["connected"] == true } }

    private fun linked(k: ClipNode, r: RustCli) {
        waitUntil(30_000, "ligar Kotlin e Rust") { k.connected(r.id) && rConnected(k, r) }
        Thread.sleep(500)
    }

    private fun rTexts(r: RustCli): List<Any?> = r.ask("clip-list", "clip_list").list("items").map { it.obj()["text"] }

    private fun rGets(r: RustCli, t: String) = waitUntil(30_000, "Rust receber '$t'") { t in rTexts(r) }

    private fun rApplied(r: RustCli, id: String) = r.await(30_000, "aplicar $id") { it["type"] == "clip_apply" && it["id"] == id }

    private fun rCopy(r: RustCli, line: String): String =
        assertNotNull(r.ask(line, "clip_copied")["id"] as? String, "Rust ignorou: $line")

    @Test
    fun textoImagemEArquivoNosDoisSentidos() = run("clip-i-tudo") { tmp, k, r ->
        linked(k, r)
        val img = File(tmp, "foto.png").also { it.writeBytes(png(1920, 1080, 700_000)) }
        val img2 = File(tmp, "foto2.png").also { it.writeBytes(png(800, 600, 1_500_000)) }
        val doc = File(tmp, "relatório final.pdf").also { writeRandom(it, 3_000_000, 31) }
        val doc2 = File(tmp, "planilha ç.xlsx").also { writeRandom(it, 2_000_001, 32) }

        // Kotlin para Rust: os mesmos ids nos dois lados, o conteúdo byte a byte.
        val t = k.copy("olá do Kotlin, ação 😀\n2ª linha")
        rApplied(r, t)
        assertEquals("olá do Kotlin, ação 😀\n2ª linha", r.ask("clip-get $t", "clip_item")["text"])
        val i = assertNotNull(k.clip.localCopy(LocalCopy.image(img.readBytes())))
        rApplied(r, i)
        val gi = r.ask("clip-get $i", "clip_item")
        assertEquals("image" to sha256File(img), gi["kind"] to gi["sha256"])
        val f = assertNotNull(k.clip.localCopy(LocalCopy.file(doc.name, "application/pdf", doc.readBytes())))
        rApplied(r, f)
        val gf = r.ask("clip-get $f", "clip_item")
        assertEquals("file" to sha256File(doc), gf["kind"] to gf["sha256"])
        val row = r.ask("clip-list", "clip_list").list("items").map { it.obj() }.first { it["id"] == f }
        assertEquals(listOf<Any?>(doc.name, "application/pdf", k.id), listOf(row["name"], row["mime"], row["origin"]))

        // Rust para Kotlin.
        val t2 = rCopy(r, "clip-copy oi do Rust, coração")
        k.applied().let {
            assertEquals(t2, it.id)
            assertText("oi do Rust, coração", it)
        }
        val i2 = rCopy(r, "clip-image ${img2.path}")
        k.applied().let {
            assertEquals(i2, it.id)
            assertContentEquals(img2.readBytes(), assertIs<Payload.Image>(it.payload).png)
        }
        val f2 = rCopy(r, "clip-file ${doc2.path}")
        k.applied().let {
            assertEquals(f2, it.id)
            val p = assertIs<Payload.File>(it.payload)
            assertEquals(doc2.name, p.name)
            assertContentEquals(doc2.readBytes(), p.bytes)
        }

        // Usar de novo leva ao outro lado; nada ecoa.
        r.cmd("clip-touch $t")
        assertEquals(t, k.applied().id)
        settle()
        k.nothingApplied()
        assertEquals(3, r.events.count { it["type"] == "clip_apply" })
    }

    @Test
    fun desligadoEmUmLadoEReligadoSemMandarOPassado() = run("clip-i-desliga") { _, k, r ->
        linked(k, r)
        for (byRust in listOf(true, false)) {
            val w = if (byRust) "rust" else "kotlin"
            fun set(on: Boolean) =
                if (byRust) r.cmd("clip-peer ${k.id} ${if (on) "on" else "off"}") else k.clip.setDevice(r.id, on)
            set(false)
            waitUntil(30_000, "cair") { !k.connected(r.id) && !rConnected(k, r) }
            k.copy("K passado $w")
            rCopy(r, "clip-copy R passado $w")
            settle()
            assertFalse(k.connected(r.id))
            assertFalse("K passado $w" in rTexts(r))
            assertFalse(k.has("R passado $w"))

            set(true)
            linked(k, r)
            k.copy("K novo $w")
            rCopy(r, "clip-copy R novo $w")
            rGets(r, "K novo $w")
            k.gets("R novo $w")
            settle()
            assertFalse("K passado $w" in rTexts(r), "Kotlin mandou o passado")
            assertFalse(k.has("R passado $w"), "Rust mandou o passado")
        }
    }

    @Test
    fun reposicaoDepoisDeReiniciarCadaLado() = run("clip-i-reinicio") { tmp, k, r ->
        linked(k, r)
        r.close()
        waitUntil(30_000, "Kotlin perder o canal") { !k.connected(r.id) }
        val id = k.copy("K pendente")
        rust(tmp, true).use { r2 ->
            assertEquals(r.id, r2.id)
            meet(k, r2)
            rGets(r2, "K pendente")
            assertTrue(r2.events.none { it["type"] == "clip_apply" && it["id"] == id }, "reposição não é para aplicar")

            linked(k, r2)
            k.stop()
            rCopy(r2, "clip-copy R pendente")
            k.restart()
            meet(k, r2)
            k.gets("R pendente")
            k.nothingApplied()
        }
    }

    @Test
    fun rustAntigoFechaOCanalEOsArquivosSeguem() = run("clip-i-rust-antigo", rClip = false) { _, k, r ->
        k.copy("secreto")
        settle()
        assertFalse(k.connected(r.id))
        k.sendsFileTo(r.id, r.recv, "ida.bin")
        rustSends(k, r)
    }

    @Test
    fun kotlinAntigoFechaOCanalEOsArquivosSeguem() = run("clip-i-kotlin-antigo", kClip = false) { _, k, r ->
        rCopy(r, "clip-copy secreto")
        settle()
        assertFalse(rConnected(k, r))
        k.sendsFileTo(r.id, r.recv, "ida.bin")
        rustSends(k, r)
    }

    private fun rustSends(k: ClipNode, r: RustCli) {
        val f = File(k.tmp, "volta.bin").also { writeRandom(it, 300_000, 9) }
        r.cmd("send ${k.id} ${f.path}")
        val t = k.ev.awaitTransfer(60_000) { it.direction == Direction.RECV && it.finished }
        assertEquals(TransferState.DONE, t.state, t.error)
        assertEquals(sha256File(f), sha256File(File(k.recv, f.name)))
    }

    /** Mais que o silêncio máximo (45 s) e que o soTimeout do aperto de mãos (20 s): só o ping segura. */
    @Test
    fun canalParadoContinuaDePe() = run("clip-i-parado") { _, k, r ->
        linked(k, r)
        k.clipEvents.clear()
        val before = r.events.count { it["type"] == "clip_state" }
        Thread.sleep(55_000)
        assertTrue(k.connected(r.id))
        assertTrue(k.clipEvents.none { it is ClipEvent.State }, "o canal caiu e voltou")
        assertEquals(before, r.events.count { it["type"] == "clip_state" })
        rApplied(r, k.copy("K depois da espera"))
        rCopy(r, "clip-copy R depois da espera")
        k.gets("R depois da espera")
    }
}

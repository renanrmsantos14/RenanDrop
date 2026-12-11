package dev.renandrop.protocol

import dev.renandrop.protocol.clip.ClipMeta
import dev.renandrop.protocol.clip.ClipMsg
import dev.renandrop.protocol.clip.ClipStore
import dev.renandrop.protocol.clip.LocalCopy
import dev.renandrop.protocol.clip.MemoryClipStore
import dev.renandrop.protocol.clip.NewItem
import dev.renandrop.protocol.clip.Payload
import dev.renandrop.protocol.clip.Upsert
import dev.renandrop.protocol.clip.Refused
import dev.renandrop.protocol.clip.backoff
import dev.renandrop.protocol.clip.capTs
import dev.renandrop.protocol.clip.wantsTs
import dev.renandrop.protocol.clip.contentId
import dev.renandrop.protocol.clip.pngPixels
import dev.renandrop.protocol.clip.safeName
import dev.renandrop.protocol.clip.validCode
import java.io.IOException
import java.net.ServerSocket
import java.net.Socket
import java.net.InetSocketAddress
import java.util.concurrent.atomic.AtomicInteger
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** Área de transferência entre dois (ou três) nós Kotlin: os cenários de `core/tests/clip.rs`. */
class ClipTest {
    private fun meet(a: ClipNode, b: ClipNode) {
        a.node.setAddresses(b.id, listOf(b.addr))
        b.node.setAddresses(a.id, listOf(a.addr))
    }

    private fun pair(a: ClipNode, b: ClipNode) {
        for (n in listOf(a, b)) n.ev.all.clear()
        a.node.pair(listOf(b.addr))
        for (n in listOf(a, b)) n.node.confirmPair(n.ev.await<NodeEvent.PairPrompt>().reqId, true)
        for (n in listOf(a, b)) assertTrue(n.ev.await<NodeEvent.PairDone>().ok)
        meet(a, b)
    }

    private fun linked(a: ClipNode, b: ClipNode) {
        waitUntil(30_000, "ligar ${a.name} e ${b.name}") { a.connected(b.id) && b.connected(a.id) }
        // Se os dois ligaram ao mesmo tempo, o desempate acontece já.
        Thread.sleep(500)
    }

    private fun use(vararg ns: ClipNode, f: () -> Unit) = try {
        f()
    } finally {
        ns.forEach { it.close() }
    }

    private fun duo(name: String, f: (ClipNode, ClipNode) -> Unit) = withTmp(name) { tmp ->
        val a = ClipNode("A", tmp)
        val b = ClipNode("B", tmp)
        use(a, b) {
            pair(a, b)
            linked(a, b)
            f(a, b)
        }
    }

    @Test
    fun entregaTextoImagemEArquivoSemEco() = duo("clip-entrega") { a, b ->
        a.copy("olá, ação")
        val first = b.applied()
        assertText("olá, ação", first)
        // O observador do sistema vê o que o app acabou de aplicar: é eco, não é cópia.
        assertNull(b.clip.localCopy(LocalCopy.text("olá, ação")))

        val img = png(1920, 1080, 700_000)
        assertNotNull(a.clip.localCopy(LocalCopy.image(img)))
        val gotImg = b.applied()
        assertContentEquals(img, assertIs<Payload.Image>(gotImg.payload).png)
        assertContentEquals(img, assertIs<Payload.Image>(b.clip.payload(gotImg.id)).png)

        val bytes = ByteArray(900_000) { (it * 7 % 253).toByte() }
        assertNotNull(a.clip.localCopy(LocalCopy.file("nota.pdf", "application/pdf", bytes)))
        val file = assertIs<Payload.File>(b.applied().payload)
        assertEquals("nota.pdf" to "application/pdf", file.name to file.mime)
        assertContentEquals(bytes, file.bytes)

        // Imagem acima de 50 MP e o que não é PNG: recusados, e o canal segue.
        assertNotNull(a.clip.localCopy(LocalCopy.image(png(10_000, 6_000, 5_000))))
        assertNotNull(a.clip.localCopy(LocalCopy.image("nao sou png".toByteArray())))
        a.copy("depois")
        assertText("depois", b.applied())
        assertEquals(1, b.clip.history(kind = "image").size)

        b.copy("do B")
        assertText("do B", a.applied())
        settle()
        a.nothingApplied()
        b.nothingApplied()

        // Usar de novo um item recebido sobe na lista e vai ao outro.
        b.clip.touch(first.id)
        assertEquals(first.id, a.applied().id)

        // Sensível, vazio e acima do limite não são guardados.
        assertNull(a.clip.localCopy(LocalCopy.text("senha", sensitive = true)))
        assertNull(a.clip.localCopy(LocalCopy.text("  \n")))
        assertNull(a.clip.localCopy(LocalCopy.text("x".repeat(1024 * 1024 + 1))))
        assertFalse(a.has("senha"))
    }

    private val code = "0123456789abcdef0123456789abcdef"

    @Test
    fun naoPareadoOuDesligadoERecusadoAntesDeQualquerDado() = withTmp("clip-recusa") { tmp ->
        val guest = Identity.generate()
        val store = MemoryStore()
        // Pareado antes da primeira abertura: nasce ligado.
        store.savePeers(listOf(PairedPeer(guest.idHex, "convidado", guest.publicKey, 1000)))
        val a = ClipNode("A", tmp, store = store)
        fun open(who: Identity): Channel {
            val s = Socket()
            s.connect(a.addr, 4000)
            s.soTimeout = 10_000
            return clientHandshake(s, who, a.node.identity.publicKey)
        }
        use(a) {
            assertFailsWith<IOException> { open(Identity.generate()) }

            // Pareado e ligado: entra. Conteúdo forjado é ignorado; bloco fora de ordem derruba.
            open(guest).use { ch ->
                ch.send(Msg.Clip(code))
                assertIs<Msg.ClipOk>(ch.recv())
                fun item(m: ClipMeta) = ch.writer.send(T_JSON, ClipMsg.Item(m).encode())
                val now = System.currentTimeMillis()
                item(ClipMeta(code, now, "text", live = true, text = "forjado"))
                item(ClipMeta(contentId("file", "../x", byteArrayOf(1)), now, "file", name = "../x", size = 1, live = true))
                ch.writer.send(T_JSON, "{\"t\":\"futuro\"}".toByteArray())
                ch.writer.send(9, byteArrayOf(1))
                item(ClipMeta(contentId("text", "", "bom".toByteArray()), now, "text", live = true, text = "bom"))
                a.gets("bom")
                assertEquals(1, a.clip.history().size)
                item(ClipMeta(code, now, "file", name = "x", size = 10))
                ch.writer.send(T_DATA, code.unhex() + byteArrayOf(0, 0, 0, 5) + ByteArray(5))
                waitUntil(10_000, "cair") { !a.connected(guest.idHex) }
            }
            // Código inválido: fecha.
            open(guest).use { ch ->
                ch.send(Msg.Clip("x"))
                assertFailsWith<IOException> { ch.recv() }
            }
            // Desligado aqui: fecha sem responder.
            a.clip.setDevice(guest.idHex, false)
            open(guest).use { ch ->
                ch.send(Msg.Clip(code))
                assertFailsWith<IOException> { ch.recv() }
            }
            assertFailsWith<IOException> { a.clip.setDevice("desconhecido", true) }
        }
    }

    @Test
    fun desligarComItemNaFilaNaoEntregaOResto() = duo("clip-fila") { a, b ->
        for (n in listOf(a, b)) n.clip.updateSettings { it.copy(maxBlobMb = 100) }
        for ((off, name) in listOf(b to "f1", a to "f2")) {
            val before = b.clip.history(kind = "file").size
            a.clip.localCopy(LocalCopy.file(name, "", ByteArray(60_000_000) { 7 }))
            val queued = "$name texto na fila"
            a.copy(queued)
            val other = if (off === a) b else a
            off.clip.setDevice(other.id, false)
            assertFalse(off.connected(other.id))
            settle()
            assertEquals(before, b.clip.history(kind = "file").size)
            assertFalse(b.has(queued))

            // Religar não manda o que ficou para trás.
            off.clip.setDevice(other.id, true)
            linked(a, b)
            a.copy("$name novo")
            b.gets("$name novo")
            assertEquals(before, b.clip.history(kind = "file").size)
            assertFalse(b.has(queued))
        }
    }

    @Test
    fun religarContaDoZeroNosDoisLados() = duo("clip-religar") { a, b ->
        a.copy("a antes")
        b.gets("a antes")
        a.clip.setDevice(b.id, false)
        waitUntil(30_000, "B perder o canal") { !b.connected(a.id) }
        a.copy("a passado")
        b.copy("b passado") // B nem sabe que foi desligado: guarda para entregar depois
        settle()
        assertTrue(!b.has("a passado") && !a.has("b passado"))

        a.clip.setDevice(b.id, true)
        linked(a, b)
        a.copy("a novo")
        b.copy("b novo")
        b.gets("a novo")
        a.gets("b novo")
        settle()
        assertFalse(b.has("a passado"), "A mandou o que copiou desligado")
        assertFalse(a.has("b passado"), "B mandou o que copiou desligado")
    }

    @Test
    fun tresAparelhosSemRepasseAoDesligado() = withTmp("clip-tres") { tmp ->
        val (a, b, c) = listOf("A", "B", "C").map { ClipNode(it, tmp) }
        use(a, b, c) {
            pair(a, b)
            pair(b, c)
            pair(a, c)
            linked(a, b)
            linked(b, c)
            linked(a, c)
            a.clip.setDevice(c.id, false)

            a.copy("só para B")
            b.gets("só para B")
            c.copy("do C")
            b.gets("do C")
            // B e C se reencontram: o inventário também não entrega o que veio de A.
            c.clip.setPaused(true)
            c.clip.setPaused(false)
            linked(b, c)
            b.copy("do B")
            c.gets("do B")
            a.gets("do B")
            settle()
            assertFalse(c.has("só para B"))
            assertFalse(a.has("do C"))

            // Recopiado em B (passado o tempo do eco): aí é cópia de B, e vai.
            Thread.sleep(1500)
            b.copy("só para B")
            c.gets("só para B")
        }
    }

    @Test
    fun listaIlegivelOuSumidaENinguemLigado() = duo("clip-lista") { a, b ->
        for (damage in listOf("{ lixo", "")) {
            a.stop()
            if (damage.isEmpty()) a.list.delete() else a.list.writeText(damage)
            a.restart()
            meet(a, b)
            assertTrue(a.clip.devices().none { it.on })
            assertNotNull(a.node.clipStatus().warning)
            a.copy("secreto $damage.")
            settle()
            assertTrue(!b.has("secreto $damage.") && !a.connected(b.id))

            // Ligar de novo conserta, sem mandar o passado.
            a.clip.setDevice(b.id, true)
            assertNull(a.node.clipStatus().warning)
            linked(a, b)
            a.copy("novo $damage.")
            b.gets("novo $damage.")
            assertFalse(b.has("secreto $damage."))
        }
    }

    @Test
    fun pausaNaoEnviaNemRecebe() = duo("clip-pausa") { a, b ->
        b.clip.setPaused(true)
        assertEquals("paused", b.node.clipStatus().state)
        assertFalse(b.connected(a.id))
        waitUntil(30_000, "A perder o canal") { !a.connected(b.id) }
        a.copy("A pausa")
        assertNull(b.clip.localCopy(LocalCopy.text("B pausa")))
        settle()
        assertTrue(!b.has("A pausa") && !a.connected(b.id))

        b.clip.setPaused(false)
        assertEquals("active", b.node.clipStatus().state)
        linked(a, b)
        b.copy("B depois")
        a.gets("B depois")
        assertFalse(a.has("B pausa"))
    }

    @Test
    fun pareamentoComAreaDeTransferenciaDesligadaFicaDesligado() = withTmp("clip-par-off") { tmp ->
        val a = ClipNode("A", tmp)
        val b = ClipNode("B", tmp)
        use(a, b) {
            for (n in listOf(a, b)) n.ev.all.clear()
            a.node.pair(listOf(b.addr))
            a.node.confirmPair(a.ev.await<NodeEvent.PairPrompt>().reqId, true, clip = false)
            b.node.confirmPair(b.ev.await<NodeEvent.PairPrompt>().reqId, true)
            for (n in listOf(a, b)) assertTrue(n.ev.await<NodeEvent.PairDone>().ok)
            assertFalse(a.clip.deviceOn(b.id))
            assertTrue(b.clip.deviceOn(a.id))
        }
    }

    @Test
    fun itemRecusadoNaoEPedidoDeNovo() = duo("clip-recusado") { a, b ->
        b.clip.updateSettings { it.copy(syncImages = false) }
        val id = assertNotNull(a.clip.localCopy(LocalCopy.image(png(100, 100, 2_000))))
        waitUntil(30_000, "B recusar a imagem") { b.clip.refused.has(id) }
        // Nem o inventário nem o aviso ao vivo pedem de novo.
        assertFalse(b.clip.needs(id, 1L))
        assertEquals(0, b.clip.history(kind = "image").size)
        // Ajuste que decide a recusa mudou: vale pedir de novo.
        b.clip.updateSettings { it.copy(syncImages = true) }
        assertTrue(b.clip.needs(id, 1L))
    }

    @Test
    fun memoriaDeRecusadosTemLimite() {
        val r = Refused(max = 3)
        for (i in 1..5) r.add("id$i", 1L)
        assertFalse(r.has("id1") || r.has("id2"))
        assertTrue(r.has("id3") && r.has("id5"))
        r.clear()
        assertFalse(r.has("id5"))
    }

    @Test
    fun recusaSoVaiAteAHoraRecusada() {
        val r = Refused()
        r.add("x", 100L)
        assertTrue(r.blocks("x", 100L) && r.blocks("x", 50L))
        assertFalse(r.blocks("x", 101L))
    }

    @Test
    fun horaAbsurdaDaRedeComLinhaOuLapideNaoBaixaDeNovo() {
        assertTrue(wantsTs(Long.MAX_VALUE, null, now = 1_000))
        assertFalse(wantsTs(Long.MAX_VALUE, 1_000L + 300_000, now = 1_000))
        assertFalse(wantsTs(1_000L + 300_001, 5L, now = 1_000))
        assertTrue(wantsTs(900L, 500L, now = 1_000))
        assertFalse(wantsTs(500L, 500L, now = 1_000))
    }

    @Test
    fun horaDaRedeNaoPassaDeAgoraMais5Min() {
        assertEquals(1_000L + 300_000, capTs(Long.MAX_VALUE, now = 1_000))
        assertEquals(500L, capTs(500, now = 1_000))
        // Lápide com hora no limite do Long: copiar de novo não estoura.
        val s = MemoryClipStore()
        val id = "a".repeat(32)
        val n = NewItem("text", "", "text/plain", "x", "eu")
        s.upsert(id, n, 1, Long.MAX_VALUE, null)
        s.delete(id, 5)
        s.copyHere(id, n, 1, now = 10, marca = 10, blob = null)
        assertEquals(Long.MAX_VALUE, s.history("", null, 10).firstOrNull()?.ts)
    }

    @Test
    fun desfazerOParDerrubaEParNovoEntraLigado() = duo("clip-par") { a, b ->
        a.copy("antes")
        b.gets("antes")
        a.node.unpair(b.id)
        assertTrue(!a.clip.deviceOn(b.id) && !a.connected(b.id))
        waitUntil(30_000, "B perder o canal") { !b.connected(a.id) }
        a.copy("sem par A")
        b.copy("sem par B")
        settle()
        assertTrue(!b.has("sem par A") && !a.has("sem par B"))

        // Par refeito: entra ligado, a partir de agora.
        pair(a, b)
        assertTrue(a.clip.deviceOn(b.id) && b.clip.deviceOn(a.id))
        linked(a, b)
        a.copy("par novo")
        b.gets("par novo")
        settle()
        assertTrue(!b.has("sem par A") && !a.has("sem par B"))

        // Desligado e pareado de novo: vale a escolha feita no pareamento, e o passado não vai.
        b.clip.setDevice(a.id, false)
        a.copy("enquanto desligado")
        pair(a, b)
        assertTrue(b.clip.deviceOn(a.id))
        linked(a, b)
        a.copy("ligado de novo")
        b.gets("ligado de novo")
        assertFalse(b.has("enquanto desligado"))
    }

    @Test
    fun reinicioComItemPendenteEntrega() = duo("clip-reinicio") { a, b ->
        b.stop()
        waitUntil(30_000, "A perder o canal") { !a.connected(b.id) }
        a.copy("pendente")
        a.stop()
        a.restart()
        b.restart()
        meet(a, b)
        b.gets("pendente")
        // Reposição entra na lista, mas não toma a área de transferência.
        b.nothingApplied()
    }

    @Test
    fun entradaAnteriorAoPareamentoNaoVale() = duo("clip-anterior") { a, b ->
        a.stop()
        a.list.writeText(a.list.readText().replace(Regex("\"desde\":\\d+"), "\"desde\":1"))
        a.restart()
        meet(a, b)
        assertFalse(a.clip.deviceOn(b.id))
        a.copy("secreto")
        settle()
        assertFalse(b.has("secreto"))
    }

    @Test
    fun primeiraAberturaLigaOsJaPareadosESoEla() = withTmp("clip-primeira") { tmp ->
        val (a, b, c) = listOf("A", "B", "C").map { ClipNode(it, tmp, open = false) }
        use(a, b, c) {
            pair(a, b)
            assertEquals("off", a.node.clipStatus().state)
            a.openClip()
            b.openClip()
            linked(a, b)
            assertFailsWith<IllegalStateException> { a.openClip() }

            // Pareado, ou par refeito, com a área de transferência fechada: desligado até alguém ligar.
            assertTrue(a.clip.deviceOn(b.id))
            a.node.closeClip()
            pair(a, c)
            pair(a, b)
            a.openClip()
            assertFalse(a.clip.deviceOn(c.id))
            assertFalse(a.clip.deviceOn(b.id))
        }
    }

    @Test
    fun erroNaAreaDeTransferenciaNaoDerrubaOEnvio() = withTmp("clip-erro") { tmp ->
        val a = ClipNode("A", tmp, open = false)
        val b = ClipNode("B", tmp)
        use(a, b) {
            val broken = object : ClipStore by MemoryClipStore() {
                override fun setting(k: String): String? = throw IOException("banco corrompido")
            }
            assertFailsWith<IOException> { a.node.openClip(a.profile, broken) {} }
            assertEquals("error" to "banco corrompido", a.node.clipStatus().let { it.state to it.error })
            pair(a, b)
            a.sendsFileTo(b.id, b.recv, "arquivo.bin")
            a.openClip()
            assertEquals("active", a.node.clipStatus().state)
        }
    }

    @Test
    fun versaoAntigaNaoRecebeNadaESegueTrocandoArquivos() = withTmp("clip-antiga") { tmp ->
        val a = ClipNode("A", tmp)
        val b = ClipNode("antigo", tmp, open = false)
        use(a, b) {
            pair(a, b)
            a.copy("secreto")
            settle()
            assertFalse(a.connected(b.id))
            a.sendsFileTo(b.id, b.recv, "ida.bin")
            b.sendsFileTo(a.id, a.recv, "volta.bin")
        }
    }

    @Test
    fun quemFechaAoReceberClipEChamadoCadaVezMenosESemRedeNunca() = withTmp("clip-espera") { tmp ->
        val old = Identity.generate()
        val store = MemoryStore()
        store.savePeers(listOf(PairedPeer(old.idHex, "antigo", old.publicKey, 1000)))
        val a = ClipNode("A", tmp, open = false, store = store)
        val calls = AtomicInteger()
        val wrong = AtomicInteger()
        ServerSocket(0).use { l ->
            spawn("antigo") {
                while (true) {
                    val s = try {
                        l.accept()
                    } catch (_: IOException) {
                        break
                    }
                    s.use {
                        try {
                            readPreamble(it.getInputStream())
                            val ch = serverHandshake(it, old) { a.node.identity.publicKey }.second
                            // A primeira e única coisa que chega é o `clip`: nenhum dado.
                            if (ch.recv() is Msg.Clip) calls.incrementAndGet() else wrong.incrementAndGet()
                        } catch (_: IOException) {
                            wrong.incrementAndGet()
                        }
                    }
                }
            }
            use(a) {
                val addr = InetSocketAddress(LOOPBACK, l.localPort)
                a.node.setAddresses(old.idHex, listOf(addr))
                a.openClip()
                a.copy("secreto")
                // A descoberta repete o mesmo endereço o tempo todo: não pode virar tentativa.
                repeat(140) {
                    Thread.sleep(100)
                    a.node.setAddresses(old.idHex, listOf(addr))
                }
                assertTrue(calls.get() in 2..4, "${calls.get()} chamadas em 14 s")

                a.clip.setNetwork(false)
                Thread.sleep(500)
                val n = calls.get()
                a.clip.peerSeen(old.idHex)
                Thread.sleep(6000)
                assertEquals(n, calls.get(), "tentou sem rede")
                a.clip.setNetwork(true)
                waitUntil(5000, "tentar quando a rede volta") { calls.get() > n }
                assertEquals(0, wrong.get())
            }
        }
    }

    @Test
    fun pecasDoProtocolo() {
        // Formato do fio, igual ao do serde no Rust.
        assertEquals("{\"t\":\"clip\",\"code\":\"$code\"}", String(Msg.Clip(code).encode()))
        assertEquals("{\"t\":\"clip_ok\",\"code\":\"$code\"}", String(Msg.ClipOk(code).encode()))
        assertEquals("{\"t\":\"inv\",\"items\":[[\"$code\",7]]}", String(ClipMsg.Inv(listOf(code to 7L)).encode()))
        val m = ClipMsg.Item(ClipMeta(code, 5, "text", "text/plain", "", 2, true, "ç"))
        for (x in listOf(m, ClipMsg.Inv(listOf(code to 7L)), ClipMsg.Want(listOf(code)), ClipMsg.Ping, ClipMsg.Pong)) {
            assertEquals(x, ClipMsg.decode(x.encode()))
        }
        assertEquals(ClipMsg.Other, ClipMsg.decode("{\"t\":\"novidade\"}".toByteArray()))
        assertFailsWith<IOException> { ClipMsg.decode("{\"t\":\"inv\",\"items\":[[\"a\"]]}".toByteArray()) }

        assertTrue(safeName("Foto 1.png") && safeName("ação.txt"))
        for (bad in listOf("", ".", "..", "a/b", "a\\b", "C:x", "a\u0000", "x".repeat(256))) assertFalse(safeName(bad), bad)
        assertTrue(validCode(code))
        for (bad in listOf("", code.uppercase(), code + "0", "g".repeat(32))) assertFalse(validCode(bad), bad)
        assertEquals(1920L * 1080, pngPixels(png(1920, 1080, 30)))
        assertNull(pngPixels(ByteArray(30)))
        assertEquals(Long.MAX_VALUE, pngPixels(png(-1, -1, 30)))
        assertEquals(listOf(2L, 4L, 8L, 256L, 300L, 300L), listOf(1, 2, 3, 8, 9, 100).map { backoff(it) })
    }

    /** "Copiar" do Compartilhar: só o escolhido recebe, nem depois de o outro religar. */
    @Test
    fun copiaSoParaOsEscolhidos() = withTmp("clip-escolhidos") { tmp ->
        val a = ClipNode("A", tmp)
        val b = ClipNode("B", tmp)
        val c = ClipNode("C", tmp)
        use(a, b, c) {
            pair(a, b)
            pair(a, c)
            linked(a, b)
            linked(a, c)
            assertNotNull(a.clip.localCopy(LocalCopy.text("só para B"), setOf(b.id)))
            assertText("só para B", b.applied())
            settle()
            c.nothingApplied()
            assertFalse(c.has("só para B"))

            c.stop()
            c.restart()
            meet(a, c)
            linked(a, c)
            settle()
            a.clip.touch(a.clip.history().first { it.text == "só para B" }.id)
            settle()
            assertFalse(c.has("só para B"))

            // Copiar de novo sem escolher vai a todos, inclusive repassando o que acabou de chegar.
            a.copy("só para B")
            c.gets("só para B")
            b.copy("de B")
            assertText("de B", a.applied())
            assertNotNull(a.clip.localCopy(LocalCopy.text("de B"), setOf(c.id)))
            c.gets("de B")
        }
    }

    @Test
    fun historicoEmMemoria() {
        val s = MemoryClipStore()
        val (a, b) = "a".repeat(32) to "b".repeat(32)
        fun t(x: String, from: String = "eu") = NewItem("text", "", "text/plain", x, from)
        s.copyHere(a, t("Ação"), 4, now = 100, marca = 100, blob = null)
        assertEquals(Upsert.INSERTED, s.upsert(b, t("outro", "x"), 5, 200, null))
        assertEquals(Upsert.UNCHANGED, s.upsert(b, t("outro", "x"), 5, 200, null))
        assertEquals(Upsert.BUMPED, s.upsert(b, t("outro", "y"), 5, 300, null))
        // Recebido nunca sai; copiado aqui só sai a partir do "desde".
        assertNull(s.outgoing(b, 0, "p"))
        assertNull(s.outgoing(a, 101, "p"))
        assertEquals("Ação", s.outgoing(a, 100, "p")?.text)
        assertEquals(listOf(a to 100L), s.inventory(0, 10, "p"))
        assertEquals(listOf(a), s.history("acao", null, 10).map { it.id })
        assertEquals(listOf(b, a), s.history("", null, 10).map { it.id })
        // Lápide: volta só com cópia mais nova, e sem contar como copiado aqui.
        s.delete(a, 400)
        assertNull(s.get(a))
        assertNull(s.outgoing(a, 0, "p"))
        assertEquals(400L, s.hasRow(a))
        assertEquals(Upsert.UNCHANGED, s.upsert(a, t("Ação", "x"), 4, 400, null))
        assertEquals(Upsert.INSERTED, s.upsert(a, t("Ação", "x"), 4, 401, null))
        assertEquals(emptyList(), s.inventory(0, 10, "p"))
        // Retenção poupa o fixado.
        s.setPinned(b, true)
        assertEquals(1, s.purge(now = 86_400_000L * 30, days = 7, maxBytes = 0))
        assertNotNull(s.get(b))
    }

    /** Só para alguns: os outros nem ficam sabendo; a última escolha vale e, sem escolha, libera a todos. */
    @Test
    fun destinosEmMemoria() {
        val s = MemoryClipStore()
        val c = "c".repeat(32)
        s.copyHere(c, NewItem("text", "", "text/plain", "só q", "eu"), 4, now = 500, marca = 500, blob = null, to = setOf("q"))
        assertNull(s.outgoing(c, 0, "p"))
        assertEquals(emptyList(), s.inventory(0, 10, "p"))
        assertEquals(listOf(c to 500L), s.inventory(0, 10, "q"))
        // Usar de novo na lista não abre para os outros.
        s.touch(c, "eu", 501, 501)
        assertNull(s.outgoing(c, 0, "p"))
        fun again(to: Set<String>?) = s.copyHere(c, NewItem("text", "", "text/plain", "só q", "eu"), 4, 502, 502, null, to)
        again(setOf("p"))
        assertNull(s.outgoing(c, 0, "q"))
        assertNotNull(s.outgoing(c, 0, "p"))
        again(null)
        assertNotNull(s.outgoing(c, 0, "q"))
    }
}

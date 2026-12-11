package dev.renandrop.protocol

import dev.renandrop.protocol.clip.Clip
import dev.renandrop.protocol.clip.ClipEvent
import dev.renandrop.protocol.clip.ClipStore
import dev.renandrop.protocol.clip.LocalCopy
import dev.renandrop.protocol.clip.MemoryClipStore
import dev.renandrop.protocol.clip.Payload
import java.io.Closeable
import java.io.File
import java.net.InetSocketAddress
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

/** Um aparelho Kotlin com área de transferência. O histórico em memória sobrevive a [restart], como o disco. */
class ClipNode(val name: String, val tmp: File, open: Boolean = true, val store: Store = MemoryStore()) : Closeable {
    val profile = File(tmp, "$name-perfil")
    val recv = File(tmp, "$name-recebidos")
    val clipStore: ClipStore = MemoryClipStore()
    val ev = KEvents()
    val clipEvents = LinkedBlockingQueue<ClipEvent>()
    var node: Node = start()
        private set

    init {
        if (open) openClip()
    }

    private fun start() =
        Node.start(store, NodeConfig(name, recv, port = 0, lanes = 2, autoAccept = true), ev.listener)

    fun openClip(): Clip = node.openClip(profile, clipStore) { clipEvents.add(it) }

    val clip: Clip get() = assertNotNull(node.clip, "$name: área de transferência fechada")
    val id: String get() = node.id
    val addr: InetSocketAddress get() = InetSocketAddress(LOOPBACK, node.port)
    val list: File get() = File(profile, "clip/aparelhos.json")

    fun stop() {
        node.close()
        Thread.sleep(300)
    }

    fun restart() {
        node = start()
        clipEvents.clear()
        openClip()
    }

    override fun close() = node.close()

    fun copy(t: String): String = assertNotNull(clip.localCopy(LocalCopy.text(t)), "$name: cópia ignorada: $t")

    fun has(t: String): Boolean = clip.history(limit = 500).any { it.text == t }

    fun gets(t: String) = waitUntil(30_000, "$name receber '$t'") { has(t) }

    fun connected(other: String): Boolean = clip.devices().any { it.id == other && it.connected }

    /** Próximo conteúdo a aplicar na área de transferência do sistema. */
    fun applied(): ClipEvent.Apply {
        val end = System.nanoTime() + 30_000_000_000L
        while (true) {
            val e = clipEvents.poll(maxOf(1, end - System.nanoTime()), TimeUnit.NANOSECONDS)
            if (e is ClipEvent.Apply) return e
            if (System.nanoTime() >= end) throw AssertionError("$name: nada foi aplicado")
        }
    }

    fun nothingApplied() {
        val all = ArrayList<ClipEvent>()
        clipEvents.drainTo(all)
        assertTrue(all.none { it is ClipEvent.Apply }, "$name aplicou: $all")
    }

    fun sendsFileTo(other: String, otherRecv: File, file: String) {
        val f = File(tmp, "origem-$name/$file")
        writeRandom(f, 300_000, 5)
        val jid = node.sendFiles(other, listOf(f))
        val t = ev.awaitTransfer(60_000) { it.id == jid && it.finished }
        assertEquals(TransferState.DONE, t.state, t.error)
        assertEquals(sha256File(f), sha256File(File(otherRecv, file)))
    }
}

/** Tempo em que um vazamento apareceria: os motores tentam ligar de novo a cada 2 s. */
fun settle() = Thread.sleep(3500)

/** Cabeçalho de PNG com as dimensões pedidas e enchimento até `len`. */
fun png(w: Int, h: Int, len: Int): ByteArray {
    val b = ByteArray(len) { (it % 251).toByte() }
    val head = byteArrayOf(0x89.toByte(), 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52)
    head.copyInto(b)
    for (i in 0 until 4) {
        b[16 + i] = (w ushr (24 - 8 * i)).toByte()
        b[20 + i] = (h ushr (24 - 8 * i)).toByte()
    }
    return b
}

fun assertText(t: String, e: ClipEvent.Apply) = assertEquals(Payload.Text(t), e.payload)

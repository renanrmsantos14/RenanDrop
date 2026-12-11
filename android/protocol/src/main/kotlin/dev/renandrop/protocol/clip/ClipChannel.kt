package dev.renandrop.protocol.clip

import dev.renandrop.protocol.Channel
import dev.renandrop.protocol.IdleTimeout
import dev.renandrop.protocol.ProtocolException
import dev.renandrop.protocol.T_DATA
import dev.renandrop.protocol.T_JSON
import dev.renandrop.protocol.unhex
import java.io.IOException

private const val SEC = 1_000_000_000L

/** Sem nada para dizer por este tempo, o canal manda um `ping`. */
private const val PING = 15 * SEC

/** Sem receber nada por este tempo, o canal caiu. */
private const val SILENCE = 45 * SEC

/** Fila de envio acima disto: o outro lado pede mais do que lê. */
private const val MAX_QUEUE = 8192

/** O que foi combinado na abertura do canal. Muda a chave de um dos lados, muda o código, e o canal deixa de valer. */
internal class Gate(val mine: String, val theirs: String) {
    @Volatile
    var closed = false
}

/**
 * Um canal aberto com um aparelho. A thread que chama [run] só lê (e dorme no soquete); a escrita
 * pega emprestada uma thread do motor enquanto houver fila. A fila guarda ids, nunca conteúdo.
 */
internal class ClipChannel(
    private val clip: Clip,
    val peer: String,
    val byMe: Boolean,
    val gate: Gate,
    private val ch: Channel,
) {
    private sealed interface Out {
        class M(val m: ClipMsg) : Out
        data object Inv : Out
        class Item(val id: String, val live: Boolean) : Out
    }

    /** Item em blocos chegando. O espaço só é reservado quando o primeiro bloco chega. */
    private class Assembly(val raw: ByteArray, val meta: ClipMeta) {
        /** Cresce conforme os blocos chegam (nunca passa do tamanho declarado): um tamanho mentido não aloca tudo de uma vez. */
        var buf = ByteArray(0)
        var got = 0

        fun append(src: ByteArray, off: Int, n: Int) {
            val need = got + n
            if (need > buf.size) {
                val grown = maxOf(need.toLong(), buf.size * 2L, 64L * 1024)
                buf = buf.copyOf(minOf(grown, meta.size).toInt())
            }
            System.arraycopy(src, off, buf, got, n)
            got += n
        }
    }

    private val queue = ArrayDeque<Out>()

    /** Alguém já está escrevendo, ou [run] ainda não começou. */
    private var draining = true

    @Volatile
    private var lastSent = System.nanoTime()
    private var asm: Assembly? = null

    fun kill() {
        gate.closed = true
        ch.close()
        synchronized(queue) { queue.clear() }
    }

    fun sendItem(id: String, live: Boolean) = post(Out.Item(id, live))

    private fun post(o: Out) {
        val start = synchronized(queue) {
            if (gate.closed) return
            queue.addLast(o)
            if (queue.size > MAX_QUEUE) {
                kill()
                return
            }
            !draining.also { draining = true }
        }
        if (start) clip.async(::drain)
    }

    private fun drain() {
        try {
            while (true) {
                val o = synchronized(queue) {
                    val n = queue.removeFirstOrNull()
                    if (n == null) draining = false
                    n
                } ?: return
                when (o) {
                    is Out.M -> send(o.m)
                    Out.Inv -> send(ClipMsg.Inv(clip.store.inventory(since(), INVENTORY, peer)))
                    is Out.Item -> item(o.id, o.live)
                }
            }
        } catch (_: Throwable) {
            kill()
        }
    }

    /** Corre o canal até cair. Nada que aconteça aqui sai daqui. */
    fun run() {
        try {
            synchronized(queue) { queue.addFirst(Out.Inv) }
            clip.async(::drain)
            clip.emit(ClipEvent.State)
            readLoop()
        } catch (_: Throwable) {
        } finally {
            kill()
            clip.unregister(this)
            clip.emit(ClipEvent.State)
            clip.poke()
        }
    }

    // ───────────── Envio: confere a permissão antes de cada quadro, e só então lê o conteúdo ─────────────

    private fun since(): Long = clip.allowed(peer, gate) ?: throw IOException("aparelho desligado")

    private fun send(m: ClipMsg) {
        val b = m.encode()
        since()
        ch.writer.send(T_JSON, b)
        lastSent = System.nanoTime()
    }

    private fun item(id: String, live: Boolean) {
        if (!validCode(id)) return
        // Não foi copiado aqui, foi antes de ligar o aparelho ou é só para outros aparelhos: não sai.
        val it = clip.store.outgoing(id, since(), peer) ?: return
        val s = clip.settings()
        val blob = it.blob ?: ByteArray(0)
        val synced = when (it.kind) {
            "text" -> it.text != null
            "image" -> s.syncImages && it.blob != null
            "file" -> s.syncFiles && it.blob != null
            else -> false
        }
        if (!synced) return
        val size = it.text?.toByteArray()?.size ?: blob.size
        send(ClipMsg.Item(ClipMeta(id, it.ts, it.kind, it.mime, it.name, size.toLong(), live, it.text)))
        val raw = id.unhex()
        val frame = ByteArray(CHUNK_HEAD + minOf(CHUNK, blob.size))
        raw.copyInto(frame)
        var off = 0
        while (off < blob.size) {
            val n = minOf(CHUNK, blob.size - off)
            for (i in 0 until 4) frame[16 + i] = (off ushr (24 - 8 * i)).toByte()
            System.arraycopy(blob, off, frame, CHUNK_HEAD, n)
            since()
            ch.writer.send(T_DATA, frame, 0, CHUNK_HEAD + n)
            lastSent = System.nanoTime()
            off += n
        }
    }

    // ───────────── Recebimento ─────────────

    private fun check() {
        since()
    }

    private fun readLoop() {
        val r = ch.reader
        var lastRecv = System.nanoTime()
        while (true) {
            val now = System.nanoTime()
            if (now - lastRecv >= SILENCE) throw IOException("o aparelho parou de responder")
            if (now - lastSent >= PING) {
                lastSent = now
                post(Out.M(ClipMsg.Ping))
            }
            // Dorme até o próximo ping ou até desistir: um IdleTimeout aqui é só o despertador.
            val sleep = minOf(PING - (now - lastSent), SILENCE - (now - lastRecv)) / 1_000_000
            ch.socket.soTimeout = sleep.coerceIn(1_000, 60_000).toInt()
            val t = try {
                r.recv()
            } catch (_: IdleTimeout) {
                continue
            }
            lastRecv = System.nanoTime()
            when (t) {
                T_JSON -> {
                    val m = ClipMsg.decode(r.buf, r.off, r.len)
                    check()
                    onMsg(m)
                }
                T_DATA -> onData(r.buf, r.off, r.len)
            }
        }
    }

    /** Ids que estouraram a memória nesta conexão: não pedidos de novo aqui (nada vai para a recusa permanente). */
    private val oom = HashSet<String>()

    private fun onMsg(m: ClipMsg) {
        when (m) {
            ClipMsg.Ping -> post(Out.M(ClipMsg.Pong))
            ClipMsg.Pong, ClipMsg.Other -> {}
            is ClipMsg.Inv -> {
                val cutoff = System.currentTimeMillis() - clip.settings().retentionDays * DAY_MS
                val ids = m.items.take(INVENTORY * 2)
                    .filter { (id, ts) -> validCode(id) && ts >= cutoff && id !in oom && clip.needs(id, ts) }
                    .map { it.first }
                if (ids.isNotEmpty()) post(Out.M(ClipMsg.Want(ids)))
            }
            is ClipMsg.Want -> m.ids.take(INVENTORY * 2).forEach { sendItem(it, false) }
            is ClipMsg.Item -> {
                asm = null // o anterior, se incompleto, é descartado
                try {
                    onClip(m.meta)
                } catch (_: OutOfMemoryError) {
                    oom.add(m.meta.id)
                }
            }
        }
    }

    /** Item que não serve é ignorado em silêncio: não derruba o canal. */
    private fun onClip(received: ClipMeta) {
        if (!validCode(received.id)) return
        // Ao vivo = acabou de ser copiado: vale a hora daqui, e o relógio do outro não importa.
        val meta = if (received.live) received.copy(ts = System.currentTimeMillis()) else received
        if (!clip.needs(meta.id, meta.ts, inv = false)) return
        val s = clip.settings()
        when (meta.kind) {
            "text" -> {
                val t = meta.text ?: return
                val b = t.toByteArray()
                if (b.isNotEmpty() && b.size <= MAX_TEXT && contentId("text", "", b) == meta.id) {
                    clip.receive(peer, meta, Payload.Text(t))
                }
            }
            "image", "file" -> {
                val wanted = if (meta.kind == "image") s.syncImages else s.syncFiles && safeName(meta.name)
                val mimeOk = meta.mime.toByteArray().size <= 127 && meta.mime.none { it.isISOControl() }
                if (wanted && mimeOk && meta.size in 1..s.maxBlob.toLong()) {
                    asm = Assembly(meta.id.unhex(), meta)
                } else if (mimeOk && meta.size > 0 && (!wanted || meta.size > s.maxBlob.toLong())) {
                    // Tipo desligado ou acima do teto: não pedir de novo a cada reconexão (zera quando os ajustes mudam).
                    clip.refused.add(meta.id, meta.ts)
                }
            }
        }
    }

    private fun onData(b: ByteArray, off: Int, len: Int) {
        val a = asm ?: return
        if (len < CHUNK_HEAD) throw ProtocolException("bloco inválido")
        for (i in 0 until 16) if (b[off + i] != a.raw[i]) return // resto de um item recusado
        val pos = (16 until CHUNK_HEAD).fold(0) { acc, i -> (acc shl 8) or (b[off + i].toInt() and 0xff) }
        val n = len - CHUNK_HEAD
        if (pos != a.got || n == 0 || n > a.meta.size - a.got) throw ProtocolException("bloco fora de ordem")
        try {
            a.append(b, off + CHUNK_HEAD, n)
        } catch (_: OutOfMemoryError) {
            // Sem memória para este item: recusa e segue (os blocos que faltam caem em "resto de um item recusado").
            asm = null
            oom.add(a.meta.id)
            return
        }
        check()
        if (a.got.toLong() == a.meta.size) {
            asm = null
            try {
                finish(a)
            } catch (_: OutOfMemoryError) {
                oom.add(a.meta.id)
            }
        }
    }

    private fun finish(a: Assembly) {
        val image = a.meta.kind == "image"
        // Id que não bate: corrompido ou forjado.
        if (contentId(a.meta.kind, if (image) "" else a.meta.name, a.buf) != a.meta.id) return
        val payload = if (image) {
            val px = pngPixels(a.buf)
            if (px == null || px !in 1..MAX_PIXELS) {
                // Hash conferido acima: o conteúdo é mesmo este e não serve; não pedir de novo.
                clip.refused.add(a.meta.id, a.meta.ts)
                return
            }
            Payload.Image(a.buf)
        } else {
            Payload.File(a.meta.name, a.meta.mime, a.buf)
        }
        clip.receive(peer, a.meta, payload)
    }
}

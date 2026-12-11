package dev.renandrop.protocol.clip

import dev.renandrop.protocol.Channel
import dev.renandrop.protocol.Msg
import dev.renandrop.protocol.Node
import dev.renandrop.protocol.PairedPeer
import dev.renandrop.protocol.ProtocolException
import dev.renandrop.protocol.clientHandshake
import dev.renandrop.protocol.closeQuietly
import dev.renandrop.protocol.spawn
import java.io.File
import java.io.IOException
import java.net.InetSocketAddress
import java.net.Socket
import java.util.concurrent.SynchronousQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit

private const val SEC = 1_000_000_000L

/** Canal que durou isto conta como bom: a espera para religar volta ao começo. */
private const val STEADY = 30 * SEC

/** Quanto tempo um conteúdo aplicado aqui é reconhecido como eco. */
private const val ECHO = 4 * SEC
private const val HOUR_MS = 3_600_000L

/** Quanto o `ts` vindo da rede pode estar à frente do relógio daqui (relógio errado do outro aparelho). */
private const val FUTURE_MS = 5 * 60_000L

/** Hora vinda da rede, limitada a agora + 5 min: um `ts` absurdo não pode fixar o item no topo nem estourar contas. */
internal fun capTs(ts: Long, now: Long = System.currentTimeMillis()): Long = minOf(ts, now + FUTURE_MS)

/**
 * Falta o item? [have] = hora da linha ou lápide daqui. Hora bruta da rede além de agora+5 min com linha ou lápide
 * existente conta como "já tenho": senão baixaria a cada reconexão e ressuscitaria o apagado.
 */
internal fun wantsTs(ts: Long, have: Long?, now: Long = System.currentTimeMillis()): Boolean {
    if (have == null) return true
    if (ts > now + FUTURE_MS) return false
    return capTs(ts, now) > have
}

/**
 * Ids que este aparelho já recusou (tipo desligado, acima do teto, sem espaço) ou que o espaço expulsou logo
 * depois de chegar: não são pedidos de novo a cada reconexão. Só em memória, no máximo [max]; zera quando os
 * ajustes que decidem isso mudam.
 */
internal class Refused(private val max: Int = 2000) {
    private val ids = LinkedHashMap<String, Long>()

    /** Recusou [id] na versão de hora [ts]; só uma cópia mais nova (hora maior) volta a valer a pena. */
    @Synchronized
    fun add(id: String, ts: Long) {
        val old = ids.remove(id)
        ids[id] = if (old == null) ts else maxOf(old, ts)
        while (ids.size > max) ids.remove(ids.keys.first())
    }

    @Synchronized
    fun has(id: String): Boolean = id in ids

    /** A oferta de hora [ts] já foi recusada (mesma versão ou mais velha)? */
    @Synchronized
    fun blocks(id: String, ts: Long): Boolean = ids[id]?.let { ts <= it } ?: false

    @Synchronized
    fun clear() = ids.clear()
}

/** Aparelho pareado e o estado da chave dele. */
data class DeviceView(val id: String, val name: String, val on: Boolean, val connected: Boolean)

data class Status(
    /** "off" (não aberta), "active", "paused" ou "error". */
    val state: String,
    /** Por que não abriu. */
    val error: String? = null,
    /** Aberta, mas com algo a avisar (lista de aparelhos ilegível ou sumida). */
    val warning: String? = null,
)

/** Espera antes de tentar de novo, em segundos: dobra a cada falha, até 5 min. */
internal fun backoff(fails: Int): Long = if (fails >= 9) 300 else minOf(1L shl fails, 300)

/**
 * Motor da área de transferência (abre por [Node.openClip]). Regra de ouro: nada sai nem entra sem
 * conferir, na hora, se o aparelho está pareado e ligado ([allowed]). Os métodos gravam em disco:
 * chame fora da thread principal.
 *
 * Bateria: parado, há uma thread por canal (dormindo no soquete) e uma de manutenção, que só acorda
 * para a próxima tentativa de ligação, para a limpeza de hora em hora ou quando algo muda.
 *
 * Ordem das travas: conns → (list | settings) → histórico. Nunca o contrário.
 */
class Clip private constructor(
    private val node: Node,
    internal val store: ClipStore,
    private val list: Devices,
    private var clock: Long,
    @Volatile private var settings: Settings,
    private val listener: (ClipEvent) -> Unit,
) {
    private class Dial(var next: Long) {
        var fails = 0
        var addrs: Set<InetSocketAddress> = emptySet()
        var busy = false
    }

    private val me = node.id
    private val conns = HashMap<String, ClipChannel>()
    private val dials = HashMap<String, Dial>()
    private val applied = ArrayList<Pair<String, Long>>()
    internal val refused = Refused()
    private val clockLock = Any()
    private val settingsLock = Any()
    private val wake = Object()
    private var woken = false

    @Volatile
    private var stop = false

    @Volatile
    private var network = true

    /** Threads de escrita, emprestadas só enquanto há o que enviar. */
    private val pool = ThreadPoolExecutor(0, Int.MAX_VALUE, 5, TimeUnit.SECONDS, SynchronousQueue()) { r ->
        Thread(r, "clip-out").also { it.isDaemon = true }
    }

    internal fun async(f: () -> Unit) = pool.execute(f)

    internal fun emit(e: ClipEvent) {
        try {
            listener(e)
        } catch (_: Exception) {
        }
    }

    /** Fecha tudo, de vez. */
    internal fun close() {
        stop = true
        killAll()
        poke()
    }

    /**
     * Relógio que só anda para frente: a ordem entre "copiei" e "liguei o aparelho" não depende de
     * acerto de hora do sistema.
     */
    private fun tick(atLeast: Long = 0): Long = synchronized(clockLock) {
        clock = maxOf(clock + 1, System.currentTimeMillis(), atLeast)
        clock
    }

    internal fun poke() = synchronized(wake) {
        woken = true
        wake.notifyAll()
    }

    // ───────────── Histórico ─────────────

    /**
     * Cópia feita neste aparelho: guarda e manda a quem está ligado. `null` = ignorada (pausada,
     * sensível, eco, vazia ou acima do limite). Com `to`, só esses aparelhos recebem, agora ou depois.
     */
    fun localCopy(c: LocalCopy, to: Set<String>? = null): String? {
        val s = settings
        if (blocked() || c.sensitive) return null
        var name = ""
        when (c.kind) {
            "text" -> if (c.text.isNullOrBlank()) return null
            "image" -> if (!s.syncImages) return null
            "file" -> {
                if (!s.syncFiles) return null
                name = c.name.map { if (badNameChar(it)) '_' else it }.joinToString("")
                if (!safeName(name)) return null
            }
            else -> return null
        }
        val bytes = c.text?.toByteArray() ?: c.bytes ?: return null
        if (bytes.isEmpty() || bytes.size > if (c.kind == "text") MAX_TEXT else s.maxBlob) return null
        val id = contentId(c.kind, name, bytes)
        // Com destino escolhido a pessoa pediu: não é eco, mesmo que o item tenha acabado de chegar de outro aparelho.
        if (to == null && recentlyApplied(id)) return null
        val item = NewItem(c.kind, name, c.mime, c.text, me)
        try {
            store.copyHere(id, item, bytes.size.toLong(), System.currentTimeMillis(), tick(), if (c.text == null) bytes else null, to)
        } catch (_: Exception) {
            return null
        }
        purge()
        emit(ClipEvent.History)
        broadcast(id)
        return id
    }

    /** Item da lista usado de novo: sobe ao topo e conta como copiado aqui (vai a quem está ligado). Cópia só para alguns segue só para eles. Pausada, só sobe ao topo. */
    fun touch(id: String) {
        val blocked = blocked()
        val ok = try {
            store.touch(id, me, System.currentTimeMillis(), if (blocked) null else tick())
        } catch (_: Exception) {
            false
        }
        if (!ok) return
        emit(ClipEvent.History)
        if (!blocked) broadcast(id)
    }

    /**
     * O app acabou de pôr este item na área de transferência do sistema: se o observador vir o mesmo
     * conteúdo nos próximos segundos, é eco.
     */
    fun markApplied(id: String) = synchronized(applied) {
        val now = System.nanoTime()
        applied.removeAll { (x, at) -> x == id || now - at >= ECHO }
        applied.add(id to now)
        Unit
    }

    private fun recentlyApplied(id: String): Boolean = synchronized(applied) {
        val now = System.nanoTime()
        applied.any { (x, at) -> x == id && now - at < ECHO }
    }

    /** `kind`: text, image, file ou `null` (todos). A busca olha texto e nome. Lança se não conseguir ler (a tela avisa). */
    fun history(query: String = "", kind: String? = null, limit: Int = 200): List<ClipItem> =
        store.history(query, kind, limit)

    fun payload(id: String): Payload? = try {
        store.get(id)?.let { it ->
            when (it.kind) {
                "text" -> store.fullText(id)?.let { t -> Payload.Text(t) }
                "image" -> store.blob(id)?.let { b -> Payload.Image(b) }
                "file" -> store.blob(id)?.let { b -> Payload.File(it.name, it.mime, b) }
                else -> null
            }
        }
    } catch (_: Exception) {
        null
    }

    fun pin(id: String, pinned: Boolean) {
        store.setPinned(id, pinned)
        emit(ClipEvent.History)
    }

    fun delete(id: String) {
        store.delete(id, System.currentTimeMillis())
        emit(ClipEvent.History)
    }

    /** Apaga tudo o que não está fixado; devolve quantos. */
    fun clear(): Int {
        val n = store.clearUnpinned(System.currentTimeMillis())
        emit(ClipEvent.History)
        return n
    }

    private fun purge() {
        val s = settings
        try {
            store.purge(System.currentTimeMillis(), s.retentionDays, s.storeCapMb * 1024 * 1024)
        } catch (_: Exception) {
        }
    }

    // ───────────── Ajustes e estado ─────────────

    fun settings(): Settings = settings

    /** Se não conseguir gravar, lança o erro e só vale o que fecha (pausar), nunca o que abre. */
    fun updateSettings(f: (Settings) -> Settings): Settings {
        var resumed = false
        var error: Exception? = null
        val now = synchronized(settingsLock) {
            val next = f(settings).clamp()
            try {
                store.setSetting("settings", next.toJson())
                resumed = settings.paused && !next.paused
                // O que decide recusar ou expulsar um item mudou: vale pedir de novo.
                if (next.syncImages != settings.syncImages || next.syncFiles != settings.syncFiles ||
                    next.maxBlobMb != settings.maxBlobMb || next.storeCapMb != settings.storeCapMb ||
                    next.retentionDays != settings.retentionDays
                ) {
                    refused.clear()
                }
                settings = next
            } catch (e: Exception) {
                error = e
                if (next.paused) settings = settings.copy(paused = true)
            }
            settings
        }
        if (now.paused) killAll()
        purge()
        if (resumed) redialAll()
        emit(ClipEvent.History)
        emit(ClipEvent.State)
        error?.let { throw it }
        return now
    }

    fun setPaused(paused: Boolean) {
        updateSettings { it.copy(paused = paused) }
    }

    private fun blocked(): Boolean = stop || settings.paused

    internal fun status(): Status = Status(
        state = if (stop) "off" else if (settings.paused) "paused" else "active",
        warning = synchronized(list) { list.warning },
    )

    // ───────────── Rede (avisos do app) ─────────────

    /** Há rede? Sem ela os canais fecham e nada é tentado; ao voltar, tenta já. Começa em `true`. */
    fun setNetwork(available: Boolean) {
        if (network == available) return
        network = available
        if (available) redialAll() else killAll()
    }

    /** A descoberta viu o aparelho agora: a espera progressiva recomeça. */
    fun peerSeen(id: String) = redial(id)

    // ───────────── Aparelhos ─────────────

    /** Aparelhos pareados e o estado da chave de cada um. */
    fun devices(): List<DeviceView> {
        val open = synchronized(conns) { conns.keys.toSet() }
        return node.peers().map { p ->
            DeviceView(p.id, p.name, synchronized(list) { list.valid(p.id, p.pairedAt) } != null, p.id in open)
        }
    }

    fun deviceOn(id: String): Boolean = myCode(id) != null

    private fun myCode(id: String): String? {
        val p = node.peer(id) ?: return null
        return synchronized(list) { list.valid(id, p.pairedAt)?.codigo }
    }

    /**
     * Liga ou desliga a área de transferência com um aparelho. Desligar vale na hora, mesmo que lance
     * erro (não conseguiu gravar); ligar conta do zero: nada copiado antes vai.
     */
    fun setDevice(id: String, on: Boolean) {
        if (on) {
            val p = node.peer(id) ?: throw IOException("aparelho não pareado")
            if (!deviceOn(id)) switchOn(id, p.pairedAt)
            return
        }
        try {
            synchronized(list) { list.remove(id) }
        } finally {
            kill(id)
            emit(ClipEvent.State)
        }
    }

    private fun switchOn(id: String, pairedAt: Long) {
        synchronized(list) { list.change(mapOf(id to Entry(tick(pairedAt)))) }
        kill(id) // um canal da combinação anterior não serve mais
        redial(id)
        emit(ClipEvent.State)
    }

    /** Pareamento desfeito (chamado antes de sair da lista de pareados). */
    internal fun peerRemoved(id: String) {
        try {
            setDevice(id, false)
        } catch (_: Exception) {
        }
    }

    /** Pareamento novo ou refeito. `keepOff`: já era pareado e estava desligado por escolha. */
    internal fun peerPaired(id: String, keepOff: Boolean) {
        val p = node.peer(id)
        try {
            if (p != null && !keepOff) return switchOn(id, p.pairedAt)
        } catch (_: Exception) {
        }
        peerRemoved(id)
    }

    // ───────────── Permissão ─────────────

    /** O canal ainda pode levar e trazer itens? Devolve o "desde" do aparelho. */
    internal fun allowed(peer: String, gate: Gate): Long? {
        if (gate.closed || blocked()) return null
        val p = node.peer(peer) ?: return null
        return synchronized(list) {
            list.valid(peer, p.pairedAt)?.takeIf { it.codigo == gate.mine && it.visto == gate.theirs }?.desde
        }
    }

    /**
     * Recebeu o código do outro lado. Código que ainda não conhecia = ele ligou a chave agora: o
     * "desde" recomeça antes de qualquer envio.
     */
    private fun meet(peer: String, mine: String, theirs: String): Gate {
        if (!validCode(theirs)) throw ProtocolException("código inválido")
        val p = node.peer(peer) ?: throw IOException("aparelho não pareado")
        synchronized(list) {
            val e = list.valid(peer, p.pairedAt)?.takeIf { it.codigo == mine } ?: throw IOException("aparelho desligado")
            if (e.visto != theirs) list.change(mapOf(peer to e.copy(desde = tick(p.pairedAt), visto = theirs)))
        }
        return Gate(mine, theirs)
    }

    // ───────────── Canais ─────────────

    private fun kill(peer: String) {
        synchronized(conns) { conns.remove(peer) }?.kill()
    }

    private fun killAll() {
        val all = synchronized(conns) { conns.values.toList().also { conns.clear() } }
        all.forEach { it.kill() }
    }

    internal fun unregister(c: ClipChannel) = synchronized(conns) {
        if (conns[c.peer] === c) conns.remove(c.peer)
        Unit
    }

    private fun broadcast(id: String) {
        synchronized(conns) { conns.values.toList() }.forEach { it.sendItem(id, true) }
    }

    /** Um canal por aparelho. Se os dois ligaram ao mesmo tempo, fica o aberto pelo de menor id. */
    private fun register(peer: String, byMe: Boolean, gate: Gate, ch: Channel): ClipChannel {
        val c = ClipChannel(this, peer, byMe, gate, ch)
        synchronized(conns) {
            val old = conns[peer]
            if (old != null) {
                val best = (me < peer) == old.byMe
                if (best && old.byMe != byMe && allowed(peer, old.gate) != null) throw IOException("já existe um canal com o aparelho")
                old.kill()
            }
            conns[peer] = c
        }
        // Alguém pode ter desligado entre a conferência e o registro.
        if (allowed(peer, gate) == null) {
            unregister(c)
            throw IOException("aparelho desligado")
        }
        return c
    }

    /** Lado que recebeu a conexão, depois do aperto de mãos e do `clip`. Quem chama fecha o soquete. */
    internal fun accept(peer: String, theirs: String, ch: Channel): ClipChannel {
        if (blocked()) throw IOException("área de transferência pausada")
        val mine = myCode(peer) ?: throw IOException("aparelho desligado")
        val c = register(peer, false, meet(peer, mine, theirs), ch)
        try {
            ch.send(Msg.ClipOk(mine))
        } catch (e: Exception) {
            unregister(c)
            throw e
        }
        return c
    }

    private fun dialOne(p: PairedPeer, addr: InetSocketAddress): ClipChannel {
        val s = Socket()
        try {
            s.tcpNoDelay = true
            s.connect(addr, 4000)
            s.soTimeout = 20_000
            val ch = clientHandshake(s, node.identity, p.publicKey)
            if (blocked()) throw IOException("área de transferência pausada")
            val mine = myCode(p.id) ?: throw IOException("aparelho desligado")
            ch.send(Msg.Clip(mine))
            val ok = ch.recv() as? Msg.ClipOk ?: throw ProtocolException("resposta inesperada")
            return register(p.id, true, meet(p.id, mine, ok.code), ch)
        } catch (t: Throwable) {
            closeQuietly(s)
            throw t
        }
    }

    // ───────────── Ligação ─────────────

    /** Primeira tentativa: o de maior id dá um instante ao outro, para não abrirem dois canais. */
    private fun firstTry(peer: String): Long = System.nanoTime() + if (me < peer) 0L else 3 * SEC / 2

    private fun redial(peer: String) {
        synchronized(dials) {
            dials[peer]?.let {
                it.fails = 0
                it.next = firstTry(peer)
            }
        }
        poke()
    }

    private fun redialAll() {
        synchronized(dials) { dials.keys.toList() }.forEach { redial(it) }
        poke()
    }

    private fun connected(peer: String): Boolean = synchronized(conns) { peer in conns }

    private fun maint() {
        var purged = System.nanoTime()
        while (!stop) {
            val wait = try {
                dialDue()
            } catch (_: Throwable) {
                60_000L
            }
            if ((System.nanoTime() - purged) / 1_000_000 >= HOUR_MS) {
                purged = System.nanoTime()
                purge()
                emit(ClipEvent.History)
            }
            synchronized(wake) {
                if (!woken) wake.wait(wait)
                woken = false
            }
        }
    }

    /** Começa as tentativas que já venceram e devolve quantos ms faltam para a próxima. */
    private fun dialDue(): Long {
        var wait = HOUR_MS
        if (blocked() || !network) return wait
        for (p in node.peers()) {
            if (!deviceOn(p.id) || connected(p.id)) continue
            val addrs = node.addressesOf(p.id)
            val left = synchronized(dials) {
                val d = dials.getOrPut(p.id) { Dial(firstTry(p.id)) }
                // A descoberta viu o aparelho (ou ele mudou de endereço): tenta já.
                val known = addrs.toSet()
                if (d.addrs != known) {
                    d.addrs = known
                    d.fails = 0
                    d.next = firstTry(p.id)
                }
                if (d.busy || addrs.isEmpty()) {
                    null
                } else {
                    (d.next - System.nanoTime()).also { if (it <= 0) d.busy = true }
                }
            } ?: continue // o fim da tentativa ou um endereço novo acorda a manutenção
            if (left > 0) {
                wait = minOf(wait, left / 1_000_000 + 1)
                continue
            }
            try {
                spawn("clip-dial") { dialAndRun(p, addrs) }
            } catch (t: Throwable) {
                dialEnded(p.id, false)
            }
        }
        return wait
    }

    private fun dialAndRun(p: PairedPeer, addrs: List<InetSocketAddress>) {
        val good = try {
            dial(p, addrs)
        } catch (_: Throwable) {
            false
        }
        dialEnded(p.id, good)
    }

    private fun dialEnded(peer: String, good: Boolean) {
        synchronized(dials) {
            dials[peer]?.let { d ->
                d.busy = false
                d.fails = if (good) 0 else minOf(d.fails + 1, 100)
                d.next = System.nanoTime() + backoff(maxOf(d.fails, 1)) * SEC
            }
        }
        poke()
    }

    /** Tenta cada endereço e fica no canal até ele cair. `true` = deu certo (zera a espera). */
    private fun dial(p: PairedPeer, addrs: List<InetSocketAddress>): Boolean {
        for (a in addrs) {
            val c = try {
                dialOne(p, a)
            } catch (_: Exception) {
                null
            }
            if (c != null) {
                val t = System.nanoTime()
                c.run()
                return System.nanoTime() - t >= STEADY || connected(p.id)
            }
            if (connected(p.id)) return true
        }
        return false
    }

    // ───────────── Recebimento ─────────────

    /** Precisa do item? (não tem, ou o outro copiou depois) */
    internal fun needs(id: String, ts: Long, inv: Boolean = true): Boolean {
        // Recusa só vale para o inventário, e só para a mesma hora ou mais velha; item ao vivo sempre passa.
        if (inv && refused.blocks(id, capTs(ts))) return false
        return wantsTs(ts, store.hasRow(id))
    }

    internal fun receive(peer: String, meta: ClipMeta, payload: Payload) {
        val blob: ByteArray?
        val item: NewItem
        when (payload) {
            is Payload.Text -> {
                blob = null
                item = NewItem(meta.kind, "", "text/plain", payload.text, peer)
            }
            is Payload.Image -> {
                blob = payload.png
                item = NewItem(meta.kind, "", "image/png", null, peer)
            }
            is Payload.File -> {
                blob = payload.bytes
                item = NewItem(meta.kind, payload.name, payload.mime, null, peer)
            }
        }
        val size = blob?.size ?: item.text.orEmpty().toByteArray().size
        val ts = capTs(meta.ts)
        val r = try {
            store.upsert(meta.id, item, size.toLong(), ts, blob)
        } catch (_: Exception) {
            return
        }
        if (r == Upsert.UNCHANGED) return
        purge()
        // O espaço ou a retenção expulsou o que acabou de chegar: não adianta pedir de novo.
        val gone = r == Upsert.INSERTED && try {
            store.hasRow(meta.id) == null
        } catch (_: Exception) {
            false
        }
        if (gone) refused.add(meta.id, ts)
        if (meta.live) {
            markApplied(meta.id)
            emit(ClipEvent.Apply(meta.id, payload))
        }
        emit(ClipEvent.History)
    }

    internal companion object {
        /** Lista em `perfil/clip/aparelhos.json`; `perfil/clip-iniciada` marca que ela já existiu. */
        fun open(node: Node, profile: File, store: ClipStore, listener: (ClipEvent) -> Unit): Clip {
            val dir = File(profile, "clip")
            dir.mkdirs()
            if (!dir.isDirectory) throw IOException("não consegui criar ${dir.path}")
            val settings = Settings.load(store.setting("settings"))
            val mark = File(profile, "clip-iniciada")
            val seen = mark.exists() || store.setting("iniciada") != null
            val list = Devices(File(dir, "aparelhos.json"))
            val how = list.load(first = !seen)
            var clock = maxOf(list.maxSince(), store.lastCopiedHere(), System.currentTimeMillis())
            if (how == Loaded.FIRST) {
                val peers = node.peers()
                clock = maxOf(clock + 1, peers.maxOfOrNull { it.pairedAt } ?: 0)
                list.change(peers.associate { it.id to Entry(clock) })
            }
            // Marca nos dois lugares que a lista já existiu: se sumir, ninguém volta ligado.
            store.setSetting("iniciada", "1")
            mark.createNewFile()
            return Clip(node, store, list, clock, settings, listener).also {
                it.purge()
                spawn("clip-maint") { it.maint() }
            }
        }
    }
}

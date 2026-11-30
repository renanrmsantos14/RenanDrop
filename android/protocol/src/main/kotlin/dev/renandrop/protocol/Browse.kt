package dev.renandrop.protocol

import java.io.IOException
import java.net.InetSocketAddress

/** Pasta que o dono do PC liberou. `id` é aleatório; o caminho real do PC nunca vem pelo fio. */
data class RemoteRoot(val id: String, val name: String)

/** Item de uma pasta liberada (pastas vêm primeiro). */
data class RemoteEntry(val name: String, val dir: Boolean, val size: Long, val mtime: Long)

data class RemoteListing(val entries: List<RemoteEntry>, val truncated: Boolean)

/** O PC recusou o pedido (sem permissão, pasta revogada, caminho inválido…); a mensagem é para o usuário. */
class RemoteRefused(message: String) : IOException(message)

/** Maior arquivo que o PC entrega por pull (igual ao `PULL_MAX_FILE` do Rust). */
internal const val PULL_MAX_FILE = 4L shl 30

/** Abre uma sessão, manda um pedido e devolve a resposta (ou lança [RemoteRefused]). */
internal fun browseRequest(me: Identity, peerPub: ByteArray, addrs: List<InetSocketAddress>, req: Msg, prog: Progress): Pair<Channel, Msg> {
    val s = connectAny(addrs, prog)
    try {
        s.soTimeout = 15_000
        val ch = clientHandshake(s, me, peerPub)
        ch.send(req)
        val resp = ch.recv()
        if (resp is Msg.Reject) throw RemoteRefused(resp.reason)
        return ch to resp
    } catch (e: Exception) {
        closeQuietly(s)
        throw e
    }
}

/** Confere a oferta que responde a um `pull`: um único arquivo, segmentos do protocolo, dentro do limite. */
internal fun checkPullOffer(m: Msg): Msg.Offer {
    val o = m as? Msg.Offer ?: throw ProtocolException("resposta inesperada do PC")
    val it = o.items.singleOrNull() ?: throw ProtocolException("o PC ofereceu mais de um arquivo")
    if (o.seg != SEG || it.dir || it.size < 0 || it.size > PULL_MAX_FILE || it.path.contains('/')) {
        throw ProtocolException("oferta inválida do PC")
    }
    return o
}

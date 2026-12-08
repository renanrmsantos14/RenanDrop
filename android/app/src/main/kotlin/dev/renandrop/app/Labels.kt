package dev.renandrop.app

import dev.renandrop.protocol.Direction
import dev.renandrop.protocol.Route
import dev.renandrop.protocol.TransferInfo
import dev.renandrop.protocol.TransferState

/** Textos da interface (mesmos do app do PC). */
fun stateLabel(s: TransferState): String = when (s) {
    TransferState.QUEUED -> "Na fila"
    TransferState.CONNECTING -> "Conectando"
    TransferState.WAITING -> "Aguardando o aceite"
    TransferState.SENDING -> "Enviando"
    TransferState.RECEIVING -> "Recebendo"
    TransferState.RETRYING -> "Tentando de novo"
    TransferState.DONE -> "Concluído"
    TransferState.FAILED -> "Falhou"
    TransferState.CANCELLED -> "Cancelado"
    TransferState.DECLINED -> "Recusado"
}

/** Rótulo de uma transferência: envio concluído vira "Entregue" (o receptor confirmou que gravou tudo). */
fun stateLabel(t: TransferInfo): String =
    if (t.direction == Direction.SEND && t.state == TransferState.DONE) "Entregue" else stateLabel(t.state)

fun routeLabel(r: Route?): String = when (r) {
    Route.LAN -> "Rede local"
    Route.TAILNET -> "Tailscale"
    Route.LOCAL -> "Neste aparelho"
    Route.INTERNET -> "Internet"
    null -> ""
}

enum class TailscaleStatus { OK, MISSING, DISCONNECTED, OFF }

/** `enabled`: opção ligada nas configurações; `hasTailnetAddress`: alguma interface tem IP da tailnet; `installed`: app instalado. */
fun tailscaleStatus(enabled: Boolean, hasTailnetAddress: Boolean, installed: Boolean): TailscaleStatus = when {
    !enabled -> TailscaleStatus.OFF
    hasTailnetAddress -> TailscaleStatus.OK
    installed -> TailscaleStatus.DISCONNECTED
    else -> TailscaleStatus.MISSING
}

fun tailscaleText(s: TailscaleStatus): String = when (s) {
    TailscaleStatus.OK -> "Tailscale conectado: aparelhos fora de casa aparecem aqui quando adicionados."
    TailscaleStatus.MISSING -> "Tailscale não encontrado: o app funciona só na rede local."
    TailscaleStatus.DISCONNECTED -> "Tailscale desconectado: só a rede local por enquanto."
    TailscaleStatus.OFF -> "Tailscale desligado nas configurações."
}

/** Percentual de uma transferência para a barra de progresso. */
fun percentOf(t: TransferInfo): Int =
    if (t.total > 0) Format.percent(t.bytes, t.total) else if (t.state == TransferState.DONE) 100 else 0

/** Linha de detalhes: estado, bytes, velocidade (só enquanto ativa). A rota é mostrada à parte. */
fun metaParts(t: TransferInfo): List<String> = buildList {
    add(stateLabel(t))
    if (t.total > 0) add("${Format.bytes(t.bytes)} de ${Format.bytes(t.total)}")
    if (!t.finished && t.speed > 0) add(Format.speed(t.speed))
}

fun directionLine(t: TransferInfo): String =
    "${if (t.direction == Direction.SEND) "Para" else "De"} ${t.peerName} · ${Format.files(t.files)}"

/** Resumo da fila para a notificação fixa. `null` quando não há nada ativo. */
data class QueueSummary(val title: String, val text: String, val percent: Int)

fun queueSummary(all: List<TransferInfo>): QueueSummary? {
    val active = all.filter { !it.finished }
    if (active.isEmpty()) return null
    val live = active.filter { it.state == TransferState.SENDING || it.state == TransferState.RECEIVING }
    val bytes = live.sumOf { it.bytes }
    val total = live.sumOf { it.total }
    val speed = live.sumOf { it.speed }
    val percent = if (total > 0) Format.percent(bytes, total) else 0
    val first = active.first()
    val verb = when (first.state) {
        TransferState.RECEIVING -> "Recebendo"
        TransferState.SENDING -> "Enviando"
        else -> stateLabel(first.state)
    }
    val title = if (active.size == 1) "$verb ${first.summary}" else "${active.size} transferências em andamento"
    val parts = buildList {
        if (active.size == 1) add(if (first.direction == Direction.SEND) "Para ${first.peerName}" else "De ${first.peerName}")
        if (total > 0) add("$percent%")
        if (speed > 0) add(Format.speed(speed))
    }
    return QueueSummary(title, parts.joinToString(" · "), percent)
}

/** Termina e ainda não foi para o histórico? Recebimento concluído precisa copiar para o destino antes. */
fun needsExport(t: TransferInfo): Boolean = t.direction == Direction.RECV && t.state == TransferState.DONE && t.paths.isNotEmpty()

/** Andamento de um envio recém-feito, para a folha do "Compartilhar" e o aviso do app. */
data class Delivery(val phase: Phase, val title: String, val detail: String, val percent: Int) {
    enum class Phase { ACTIVE, DELIVERED, FAILED }
}

/**
 * Resume os envios de `ids` (um por aparelho escolhido). Entregue só quando todos terminaram com a confirmação do
 * receptor; enquanto isso diz o que está acontecendo, inclusive o motivo de estar tentando de novo.
 */
fun deliveryOf(ids: List<String>, all: List<TransferInfo>): Delivery {
    val mine = all.filter { it.id in ids }
    if (mine.isEmpty()) return Delivery(Delivery.Phase.ACTIVE, "Preparando o envio…", "", 0)
    val names = mine.map { it.peerName }.distinct().joinToString(", ")
    val total = mine.sumOf { it.total }
    val percent = if (total > 0) Format.percent(mine.sumOf { it.bytes }, total) else 0
    if (mine.all { it.state == TransferState.DONE }) {
        return Delivery(Delivery.Phase.DELIVERED, "Entregue para $names", mine.first().summary, 100)
    }
    val open = mine.firstOrNull { !it.finished }
    if (open == null) {
        val bad = mine.first { it.state != TransferState.DONE }
        val title = when (bad.state) {
            TransferState.DECLINED -> "${bad.peerName} recusou o envio"
            TransferState.CANCELLED -> "Envio cancelado"
            else -> "Não foi entregue para ${bad.peerName}"
        }
        return Delivery(Delivery.Phase.FAILED, title, bad.error.orEmpty(), percent)
    }
    val who = open.peerName
    return when (open.state) {
        TransferState.WAITING -> Delivery(Delivery.Phase.ACTIVE, "Aguardando $who aceitar", open.summary, percent)
        TransferState.SENDING -> Delivery(
            Delivery.Phase.ACTIVE,
            "Enviando para $who",
            listOfNotNull("${percentOf(open)}%", if (open.speed > 0) Format.speed(open.speed) else null).joinToString(" · "),
            percent,
        )
        TransferState.RETRYING -> Delivery(
            Delivery.Phase.ACTIVE,
            "Tentando de novo",
            listOfNotNull(open.error, "Continua sozinho até $who responder").joinToString(" · "),
            percent,
        )
        else -> Delivery(Delivery.Phase.ACTIVE, "Conectando a $who…", open.summary, percent)
    }
}

/** Envios que a tela acompanha até o fim, para avisar "Entregue" (ou a falha) uma vez só. */
class DeliveryWatch {
    private class Group(val ids: List<String>, var seen: Boolean = false)

    private val groups = ArrayList<Group>()

    fun track(ids: List<String>) {
        if (ids.isNotEmpty()) groups.add(Group(ids))
    }

    /** Envios que terminaram desde a última chamada. Some da lista (limpou, reenviou) sem avisar. */
    fun finished(all: List<TransferInfo>): List<Delivery> {
        val out = ArrayList<Delivery>()
        val it = groups.iterator()
        while (it.hasNext()) {
            val g = it.next()
            val present = all.any { t -> t.id in g.ids }
            if (!present) {
                if (g.seen) it.remove()
                continue
            }
            g.seen = true
            val d = deliveryOf(g.ids, all)
            if (d.phase != Delivery.Phase.ACTIVE) {
                out.add(d)
                it.remove()
            }
        }
        return out
    }
}

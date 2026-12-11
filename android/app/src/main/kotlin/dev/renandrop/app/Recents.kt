package dev.renandrop.app

import dev.renandrop.protocol.Direction
import dev.renandrop.protocol.TransferInfo
import dev.renandrop.protocol.TransferState
import dev.renandrop.protocol.clip.ClipItem

/** O que aparece em "Recentes": cabeçalho de dia, transferência em andamento (ou envio que falhou e pode repetir) e o histórico. */
sealed interface Recent {
    val key: String

    /** `n`: quantos cabeçalhos com o mesmo rótulo já vieram antes (a chave não pode repetir). */
    data class Day(val label: String, val n: Int = 0) : Recent {
        override val key get() = "d:$label:$n"
    }

    data class Live(val t: TransferInfo) : Recent {
        override val key get() = "t:${t.id}"
    }

    /** Item copiado (texto, imagem ou arquivo da área de transferência), na mesma lista dos arquivos. */
    data class Clip(val item: ClipItem) : Recent {
        override val key get() = "c:${item.id}"
    }

    /** `times`: envios iguais seguidos somados neste cartão; `anchor`: o mais antigo deles, para a chave não mudar a cada repetição. */
    data class Past(val e: HistoryEntry, val times: Int = 1, val anchor: String = e.id) : Recent {
        override val key get() = "h:$anchor"
    }
}

/**
 * Monta "Recentes": em andamento no topo, depois o histórico (sem repetir o que já está nos dois), com um cabeçalho
 * por dia. Envios concluídos seguidos, iguais (aparelho e resumo) e do mesmo dia, viram um cartão só.
 */
fun recentItems(s: Snapshot, now: Long = System.currentTimeMillis()): List<Recent> = recentItems(s.history, s.transfers, now)

fun recentItems(history: List<HistoryEntry>, transfers: List<TransferInfo>, now: Long): List<Recent> {
    val live = transfers.filter { !it.finished || (it.direction == Direction.SEND && it.state != TransferState.DONE) }
    val shownIds = live.map { "${it.id}-${it.startedMs}" }.toSet()
    val out = ArrayList<Recent>()
    var day: String? = null
    fun head(label: String) {
        if (label == day) return
        day = label
        out.add(Recent.Day(label, out.count { it is Recent.Day && it.label == label }))
    }
    for (t in live) {
        head(Format.dayLabel(now, now))
        out.add(Recent.Live(t))
    }
    for (e in history) {
        if (e.id in shownIds) continue
        val label = Format.dayLabel(e.ts, now)
        val last = out.lastOrNull() as? Recent.Past
        if (last != null && label == day && repeats(last.e, e)) {
            out[out.size - 1] = last.copy(times = last.times + 1, anchor = e.id)
        } else {
            head(label)
            out.add(Recent.Past(e))
        }
    }
    return out
}

private fun repeats(a: HistoryEntry, b: HistoryEntry): Boolean =
    a.dir == Direction.SEND && b.dir == Direction.SEND && a.state == TransferState.DONE && b.state == TransferState.DONE &&
        a.peer == b.peer && a.summary == b.summary

/** Tipo do arquivo, para o ícone do cartão. `MANY`: vários arquivos numa transferência só. */
enum class FileKind(val icon: Icon) {
    MANY(Icon.STACK), IMAGE(Icon.IMAGE), VIDEO(Icon.VIDEO), AUDIO(Icon.AUDIO), DOC(Icon.DOC), ARCHIVE(Icon.ARCHIVE), OTHER(Icon.FILE)
}

private val KIND_BY_EXT: Map<String, FileKind> = buildMap {
    fun all(kind: FileKind, vararg exts: String) = exts.forEach { put(it, kind) }
    all(FileKind.IMAGE, "jpg", "jpeg", "png", "gif", "webp", "heic", "heif", "bmp", "svg", "avif")
    all(FileKind.VIDEO, "mp4", "mov", "mkv", "webm", "avi", "3gp", "m4v")
    all(FileKind.AUDIO, "mp3", "m4a", "wav", "ogg", "opus", "flac", "aac")
    all(FileKind.DOC, "pdf", "doc", "docx", "xls", "xlsx", "csv", "ppt", "pptx", "txt", "md", "odt", "ods", "rtf")
    all(FileKind.ARCHIVE, "zip", "rar", "7z", "tar", "gz", "apk")
}

/** Pelo tipo MIME quando o recebimento guardou um; senão, pela extensão do nome. */
fun fileKind(summary: String, files: Int, mime: String? = null): FileKind {
    if (files > 1) return FileKind.MANY
    when (mime?.substringBefore('/')) {
        "image" -> return FileKind.IMAGE
        "video" -> return FileKind.VIDEO
        "audio" -> return FileKind.AUDIO
    }
    return KIND_BY_EXT[summary.substringAfterLast('.', "").lowercase()] ?: FileKind.OTHER
}

/** Falha dita em português: o que aconteceu e, quando dá, o que fazer. O erro técnico fica em "Detalhes". */
data class Failure(val title: String, val reason: String)

fun failureOf(dir: Direction, peer: String, state: TransferState, error: String?): Failure {
    val e = error.orEmpty().lowercase()
    val send = dir == Direction.SEND
    val notSaved = "não foi possível salvar" in e
    val title = when {
        notSaved -> "Chegou de $peer, mas não foi salvo"
        send -> "Não chegou em $peer"
        else -> "Não foi recebido de $peer"
    }
    val reason = when {
        state == TransferState.CANCELLED -> "A transferência foi cancelada."
        state == TransferState.DECLINED -> if (send) "$peer recusou o envio." else "O recebimento foi recusado."
        "espaço" in e || "space" in e || "enospc" in e -> "Faltou espaço para guardar. Libere espaço e tente de novo."
        notSaved -> "Não deu para gravar na pasta de recebimento. Confira a pasta em Ajustes."
        "paread" in e || "não reconhece" in e -> "Os aparelhos não estão mais pareados. Pareie de novo para enviar."
        listOf("falha de rede", "desconectou", "timed out", "timeout", "refused", "unreachable").any { it in e } ->
            "$peer não respondeu. Veja se está ligado e na mesma rede."
        else -> "Algo deu errado no caminho. Tente de novo."
    }
    return Failure(title, reason)
}

/** Linha de sentido de um item concluído: "↓ Recebido de PC · 2,4 MB · 10:12". */
fun pastLine(e: HistoryEntry, times: Int = 1): String = buildList {
    add(if (e.dir == Direction.SEND) "↑ Enviado para ${e.peer}" else "↓ Recebido de ${e.peer}")
    if (times > 1) add("$times vezes")
    add(Format.bytes(e.bytes))
    add(Format.time(e.ts))
    e.saved?.where?.takeIf { it.isNotBlank() }?.let { add(it) }
}.joinToString(" · ")

/** Linha de uma transferência em andamento: "↑ Enviando para PC · 42% · 1,2 MB/s". */
fun liveLine(t: TransferInfo): String = buildList {
    val send = t.direction == Direction.SEND
    val who = if (send) "para ${t.peerName}" else "de ${t.peerName}"
    val arrow = if (send) "↑" else "↓"
    add(
        when (t.state) {
            TransferState.SENDING -> "$arrow Enviando $who"
            TransferState.RECEIVING -> "$arrow Recebendo $who"
            else -> "$arrow ${stateLabel(t.state)}, $who"
        },
    )
    if (t.total > 0) add("${percentOf(t)}%")
    if (t.speed > 0) add(Format.speed(t.speed))
}.joinToString(" · ")

/**
 * Histórico de exemplo para as provas de tela (só em build de depuração): foto recebida (`photo`: onde ela está, para a
 * miniatura), PDF recebido, enviado 3 vezes, falha e um item de ontem.
 */
fun sampleHistory(now: Long, photo: String? = null): List<HistoryEntry> {
    val min = 60_000L
    val pc = "BETINHOS-RENAN"
    val where = "Downloads/RenanDrop"
    fun sent(n: Int, ago: Long) =
        HistoryEntry("seed-s$n", now - ago, Direction.SEND, pc, "Fotos da viagem.zip", 1, 184L * 1024 * 1024, TransferState.DONE, null, null)
    return listOf(
        HistoryEntry(
            "seed-r0", now - 2 * min, Direction.RECV, "Pixel do Renan", "Foto da praia.jpg", 1, 3_355_443, TransferState.DONE, null,
            Saved(photo, "image/jpeg", null, where),
        ),
        HistoryEntry(
            "seed-r1", now - 5 * min, Direction.RECV, pc, "Contrato assinado.pdf", 1, 2_516_582, TransferState.DONE, null,
            Saved("content://dev.renandrop.seed/contrato", "application/pdf", null, where),
        ),
        sent(3, 20 * min),
        sent(2, 25 * min),
        sent(1, 30 * min),
        HistoryEntry(
            "seed-f1", now - 60 * min, Direction.SEND, pc, "Planilha de custos.xlsx", 1, 48_230, TransferState.FAILED,
            "falha de rede: Connection timed out", null,
        ),
        HistoryEntry(
            "seed-r2", now - 26 * 60 * min, Direction.RECV, "Pixel do Renan", "IMG_2041.jpg e mais 4", 5, 14_889_000, TransferState.DONE, null,
            Saved(null, null, null, where),
        ),
    )
}

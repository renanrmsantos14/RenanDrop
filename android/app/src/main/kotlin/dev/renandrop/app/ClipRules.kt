package dev.renandrop.app

import dev.renandrop.protocol.clip.DeviceView
import dev.renandrop.protocol.clip.MAX_TEXT

/** Regras puras da área de transferência no Android (sem Context), para teste na JVM. */

/** Maior PNG convertido de foto: cabe no limite padrão (10 MB) de qualquer aparelho. */
internal const val PNG_MAX = 8 * 1024 * 1024

/** Nome de arquivo guardado no cache e no histórico: um componente só, sem caracteres de caminho, no máximo 120. */
internal fun cleanClipName(raw: String?): String {
    val last = raw.orEmpty().substringAfterLast('/').substringAfterLast('\\')
    val cleaned = last.map { if (it.isISOControl() || it == ':' || it == '*' || it == '?' || it == '"' || it == '<' || it == '>' || it == '|') '_' else it }
        .joinToString("").trim().trimEnd('.', ' ')
    if (cleaned.isEmpty() || cleaned.all { it == '.' || it == '_' }) return "arquivo"
    if (cleaned.length <= 120) return cleaned
    val dot = cleaned.lastIndexOf('.')
    val ext = if (dot > 0 && cleaned.length - dot <= 16) cleaned.substring(dot) else ""
    return cleaned.take(120 - ext.length) + ext
}

/**
 * Só `content://` de outro app: arquivo (`file://`) daria acesso a caminho cru, e o provedor do próprio app daria eco.
 * A autoridade verdadeira vem depois do último `@` (`content://0@<pkg>.files/...` é o mesmo provedor, com usuário).
 */
internal fun uriAllowed(scheme: String?, authority: String?, pkg: String): Boolean =
    scheme == "content" && authority != null && authority.substringAfterLast('@') != "$pkg.files"

internal enum class IntakeKind { TEXT, PNG, IMAGE, FILE }

/** O que fazer com um conteúdo lido: texto (`.txt` pequeno), PNG direto, outra imagem (tenta virar PNG) ou arquivo. */
internal fun intakeKind(mime: String, name: String, size: Int): IntakeKind {
    val m = mime.lowercase()
    return when {
        m == "image/png" -> IntakeKind.PNG
        m.startsWith("image/") -> IntakeKind.IMAGE
        m.startsWith("text/") && size <= MAX_TEXT && name.substringAfterLast('.', "").lowercase() in setOf("", "txt") -> IntakeKind.TEXT
        else -> IntakeKind.FILE
    }
}

/**
 * Vale decodificar a imagem para virar PNG? PNG de foto fica perto de 1/3 dos pixels crus (4 bytes cada):
 * se a estimativa já passa do teto, nem decodifica (levava segundos e memória numa foto de 12 MP).
 */
internal fun worthConverting(width: Int, height: Int, capBytes: Int): Boolean =
    width > 0 && height > 0 && width.toLong() * height <= minOf(capBytes, PNG_MAX).toLong() * 3 / 4

enum class ClipOutcome { SENT, SAVED, ERROR }

/** `partial`: foi, mas não tudo ou não para todos; o aviso precisa de tempo para ser lido. */
data class ClipSendResult(val outcome: ClipOutcome, val title: String, val sub: String, val partial: Boolean = false)

/** Texto de retorno de um envio manual (bloco, notificação, compartilhar). `chosen`: as contas são só dos aparelhos escolhidos. */
fun sendOutcome(sent: Int, connected: Int, enabled: Int, paused: Boolean, error: String?, chosen: Boolean = false): ClipSendResult = when {
    sent > 0 && connected > 0 -> {
        val waiting = if (chosen) enabled - connected else 0
        val rest = if (waiting > 0) ". $waiting fora da rede recebe${if (waiting > 1) "m" else ""} na lista ao voltar" else ""
        ClipSendResult(ClipOutcome.SENT, "Enviado", "Para $connected aparelho${if (connected > 1) "s" else ""}$rest", partial = waiting > 0)
    }
    sent > 0 && enabled == 0 ->
        ClipSendResult(ClipOutcome.SAVED, "Salvo no histórico", "Nenhum aparelho com a área de transferência ligada")
    sent > 0 && chosen -> ClipSendResult(
        ClipOutcome.SAVED, "Salvo no histórico",
        if (enabled > 1) "Entra na lista dos aparelhos quando eles voltarem à rede" else "Entra na lista do aparelho quando ele voltar à rede",
    )
    sent > 0 -> ClipSendResult(ClipOutcome.SAVED, "Salvo no histórico", "Vai quando houver aparelho conectado")
    paused -> ClipSendResult(ClipOutcome.ERROR, "Em pausa", "A área de transferência está pausada")
    error != null -> ClipSendResult(ClipOutcome.ERROR, "Não enviado", error)
    else -> ClipSendResult(ClipOutcome.ERROR, "Nada para enviar", "Conteúdo ignorado ou acima do limite")
}

/** Dá para copiar para os aparelhos marcados na folha do Compartilhar? E a linha que explica os dois botões. */
data class CopyChoice(val enabled: Boolean, val hint: String)

fun copyChoice(selected: Set<String>, devices: List<DeviceView>, paused: Boolean): CopyChoice {
    val chosen = devices.filter { it.id in selected }
    val off = chosen.filter { !it.on }
    val names = off.joinToString(", ") { it.name }
    return when {
        selected.isEmpty() -> CopyChoice(false, "Escolha pelo menos um aparelho.")
        paused -> CopyChoice(false, "Copiar está em pausa no RenanDrop. Enviar funciona normalmente.")
        off.isNotEmpty() && off.size == chosen.size -> CopyChoice(false, "Só dá para enviar: área de transferência desligada em $names.")
        off.isNotEmpty() -> CopyChoice(true, "Copiar não vai para $names: área de transferência desligada.")
        else -> CopyChoice(true, "Copiar põe na área de transferência. Enviar salva como arquivo.")
    }
}

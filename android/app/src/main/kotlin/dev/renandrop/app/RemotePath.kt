package dev.renandrop.app

import dev.renandrop.protocol.RemoteRefused
import java.text.Normalizer

/** Regras puras da tela "Pastas do PC" (testadas na JVM). Caminhos sempre relativos à pasta liberada, com '/'. */
object RemotePath {
    fun child(path: String, name: String): String = if (path.isEmpty()) name else "$path/$name"

    fun parent(path: String): String = path.substringBeforeLast('/', "")

    /** "PastaDeTeste › Fotos › 2024". */
    fun crumb(root: String, path: String): String =
        (listOf(root) + path.split('/').filter { it.isNotEmpty() }).joinToString(" › ")

    /** Busca no nível atual: ignora maiúsculas e acentos ("acao" acha "Ação"). */
    fun <T> filter(items: List<T>, query: String, name: (T) -> String): List<T> {
        val q = fold(query.trim())
        return if (q.isEmpty()) items else items.filter { fold(name(it)).contains(q) }
    }

    private fun fold(s: String): String =
        Normalizer.normalize(s, Normalizer.Form.NFD).replace(Regex("\\p{M}+"), "").lowercase()

    /** Mensagem para a pessoa: recusas do PC viram instrução; falha de rede vira "o PC não respondeu". */
    fun error(e: Throwable): String = when {
        e is RemoteRefused && e.message == NO_ACCESS ->
            "O PC ainda não deixou este aparelho navegar. No PC, toque em ⋯ ao lado deste aparelho e ligue “Pode navegar nas pastas liberadas”."
        e is RemoteRefused -> (e.message ?: "O PC recusou o pedido").replaceFirstChar { it.uppercase() } + "."
        else -> "O PC não respondeu. Ele precisa estar ligado e com o RenanDrop aberto; fora de casa, com o Tailscale ligado nos dois."
    }

    /** Texto exato da recusa do núcleo Rust quando o aparelho não tem `can_browse`. */
    const val NO_ACCESS = "este aparelho não tem acesso às pastas do PC"
}

package dev.renandrop.protocol.clip

import dev.renandrop.protocol.Json
import dev.renandrop.protocol.ProtocolException
import dev.renandrop.protocol.hex
import dev.renandrop.protocol.long
import dev.renandrop.protocol.obj
import dev.renandrop.protocol.randomBytes
import dev.renandrop.protocol.str
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption

internal data class Entry(
    /** Só itens copiados aqui a partir desta marca vão para o aparelho. */
    val desde: Long,
    /** Sorteado a cada vez que a chave é ligada aqui; vai na abertura do canal. */
    val codigo: String = randomBytes(16).hex(),
    /** Último código recebido do outro lado. */
    val visto: String? = null,
)

internal enum class Loaded {
    READ,

    /** Primeira abertura: o arquivo nunca existiu. */
    FIRST,

    /** Sumiu ou está ilegível: ninguém ligado. */
    LOST,
}

/** Quem participa da área de transferência (`clip/aparelhos.json`). Na dúvida, ninguém. */
internal class Devices(private val path: File) {
    private var map: Map<String, Entry> = emptyMap()

    /** Por que a lista não pôde ser lida (ninguém ligado), para mostrar na tela. */
    var warning: String? = null
        private set

    /** [first] = nada indica que o arquivo já existiu. */
    fun load(first: Boolean): Loaded {
        val problem = try {
            map = Json.parse(Files.readAllBytes(path.toPath())).obj().mapValues { (_, v) ->
                val o = v.obj()
                val visto = o["visto"]
                if (visto != null && visto !is String) throw ProtocolException("código inválido")
                Entry(o.long("desde"), o.str("codigo"), visto as String?)
            }
            return Loaded.READ
        } catch (_: java.nio.file.NoSuchFileException) {
            if (first) return Loaded.FIRST
            "a lista de aparelhos sumiu"
        } catch (_: Exception) {
            "a lista de aparelhos está ilegível"
        }
        warning = "$problem; a área de transferência está desligada em todos. Ligue de novo os que quiser."
        return Loaded.LOST
    }

    private fun write(m: Map<String, Entry>) {
        val json = Json.write(m.mapValues { (_, e) -> linkedMapOf("desde" to e.desde, "codigo" to e.codigo, "visto" to e.visto) })
        val tmp = File(path.parentFile, "${path.nameWithoutExtension}.tmp")
        try {
            FileOutputStream(tmp).use {
                it.write(json)
                it.fd.sync()
            }
            Files.move(tmp.toPath(), path.toPath(), StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE)
        } catch (e: Exception) {
            throw IOException("não consegui gravar a lista de aparelhos", e)
        }
    }

    /** Entrada que vale: existe e o "desde" não é anterior ao pareamento. */
    fun valid(id: String, pairedAt: Long): Entry? = map[id]?.takeIf { it.desde >= pairedAt }

    fun maxSince(): Long = map.values.maxOfOrNull { it.desde } ?: 0

    /** Liga ou altera: só passa a valer depois de gravado. */
    fun change(entries: Map<String, Entry>) {
        val m = map + entries
        write(m)
        map = m
        warning = null
    }

    /**
     * Desliga: vale na hora, mesmo que a gravação falhe. Nesse caso tenta apagar o arquivo, para o
     * aparelho não voltar ligado na próxima abertura.
     */
    fun remove(id: String) {
        if (id !in map) return
        map = map - id
        try {
            write(map)
        } catch (e: IOException) {
            path.delete()
            throw e
        }
    }
}

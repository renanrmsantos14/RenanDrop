package dev.renandrop.protocol.clip

import dev.renandrop.protocol.Json
import dev.renandrop.protocol.ProtocolException
import dev.renandrop.protocol.obj

/** Ajustes da área de transferência (JSON em [ClipStore.setting], chave "settings", com os nomes do núcleo Rust). */
data class Settings(
    /** Dias de histórico (fixados não expiram). */
    val retentionDays: Long = 7,
    val paused: Boolean = false,
    val syncImages: Boolean = true,
    val syncFiles: Boolean = true,
    val maxBlobMb: Long = 10,
    /** Teto do espaço de imagens e arquivos no histórico (MB). */
    val storeCapMb: Long = 500,
) {
    fun clamp(): Settings = copy(
        retentionDays = retentionDays.coerceIn(1, 3650),
        maxBlobMb = maxBlobMb.coerceIn(1, 100),
        storeCapMb = storeCapMb.coerceIn(10, 10_000),
    )

    /** Teto de uma imagem ou arquivo, em bytes. */
    val maxBlob: Int get() = maxBlobMb.coerceIn(1, 100).toInt() * 1024 * 1024

    internal fun toJson(): String = String(
        Json.write(
            linkedMapOf(
                "retention_days" to retentionDays, "paused" to paused, "sync_images" to syncImages,
                "sync_files" to syncFiles, "max_blob_mb" to maxBlobMb, "store_cap_mb" to storeCapMb,
            ),
        ),
        Charsets.UTF_8,
    )

    internal companion object {
        /** `null` = nunca gravado. Ajustes ilegíveis: pausada, até alguém conferir. */
        fun load(json: String?): Settings {
            if (json == null) return Settings()
            return try {
                val o = Json.parse(json.toByteArray()).obj()
                val d = Settings()
                Settings(
                    o.field("retention_days", d.retentionDays),
                    o.field("paused", d.paused),
                    o.field("sync_images", d.syncImages),
                    o.field("sync_files", d.syncFiles),
                    o.field("max_blob_mb", d.maxBlobMb),
                    o.field("store_cap_mb", d.storeCapMb),
                ).clamp()
            } catch (_: Exception) {
                Settings(paused = true)
            }
        }

        /** Ausente = padrão; de outro tipo = ilegível. */
        private inline fun <reified T : Any> Map<String, Any?>.field(k: String, d: T): T =
            if (!containsKey(k)) d else this[k] as? T ?: throw ProtocolException("ajuste '$k' inválido")
    }
}

package dev.renandrop.app

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Shader
import dev.renandrop.protocol.Identity
import dev.renandrop.protocol.PairedPeer
import dev.renandrop.protocol.clip.NewItem
import java.io.ByteArrayOutputStream
import java.io.File
import java.security.MessageDigest

/**
 * Só no build de depuração (o de publicação tem um `DebugSeed` vazio): semeia o histórico da área de transferência com
 * itens de mentira para as provas de tela do CI (`scripts/android-prints.sh`). Modos: `full` (itens variados, um fixado),
 * `empty` (apaga tudo), `paused` e `resume` (pausa geral), `peers` (três aparelhos pareados; na
 * 1ª vez grava e pede para reabrir o app, na 2ª liga a área de transferência de dois deles).
 */
object DebugSeed {
    fun seed(engine: Engine, mode: String) {
        Thread({
            try {
                if (mode == "peers") peers(engine) else run(engine, mode)
            } catch (_: Exception) {
            }
        }, "debug-seed").start()
    }

    private fun peers(engine: Engine) {
        engine.awaitClip(30_000) ?: return
        Thread.sleep(1_000)
        val known = engine.snapshot.peers.associate { it.name to it.id }
        if (known.isEmpty()) {
            val dir = File(engine.app.filesDir, "node")
            KeystoreStore(dir).savePeers(PEERS.map { n -> Identity.generate().let { PairedPeer(it.idHex, n, it.publicKey, 1000) } })
        } else {
            PEERS.take(2).forEach { n -> known[n]?.let { engine.clipSetDevice(it, true) } }
            known[PEERS.last()]?.let { engine.clipSetDevice(it, false) }
        }
    }

    private val PEERS = listOf("Notebook da Maria", "PC da recepção", "Tablet Android")

    private fun run(engine: Engine, mode: String) {
        engine.awaitClip(30_000) ?: return
        val store = engine.clipStoreForSeed() ?: return
        val now = System.currentTimeMillis()
        when (mode) {
            "paused" -> engine.clipSetPaused(true) {}
            "resume" -> engine.clipSetPaused(false) {}
            "empty" -> {
                store.history("", null, 1000).forEach { store.delete(it.id, now) }
                engine.seedHistory(emptyList())
                engine.clipHistoryChanged()
            }
            else -> {
                // O id deste aparelho chega no primeiro snapshot depois de o canal abrir.
                var me = engine.snapshot.clip.selfId
                var tries = 0
                while (me == null && tries++ < 50) {
                    Thread.sleep(100)
                    me = engine.snapshot.clip.selfId
                }
                val self = me ?: "este-aparelho"
                val other = "outro-aparelho"
                fun id(label: String): String = MessageDigest.getInstance("MD5").digest(label.toByteArray()).joinToString("") { "%02x".format(it) }
                fun text(label: String, body: String, origin: String, ago: Long, pinned: Boolean = false) {
                    val id = id(label)
                    store.upsert(id, NewItem("text", "", "text/plain", body, origin), body.length.toLong(), now - ago, null)
                    if (pinned) store.setPinned(id, true)
                }
                val min = 60_000L
                text("t1", "https://exemplo.com/proposta-123", self, 40 * min, pinned = true)
                text("t2", "Reunião de alinhamento\nQuinta, 14h30, sala 2\nPauta: orçamento e prazos", other, 2 * min)
                val png = samplePng()
                val img = id("i1")
                store.upsert(img, NewItem("image", "", "image/png", null, self), png.size.toLong(), now - 9 * min, png)
                val pdf = "%PDF-1.4 exemplo".toByteArray()
                store.upsert(id("f1"), NewItem("file", "orcamento-dezembro.pdf", "application/pdf", null, other), 184_320L, now - 25 * min, pdf)
                text("t3", "Lista: pão, leite, café, frutas", self, 3 * 60 * min)
                text("t4", "Código de confirmação 482913", other, 26 * 60 * min)
                engine.clipHistoryChanged()
            }
        }
    }

    private fun samplePng(): ByteArray {
        val bmp = Bitmap.createBitmap(320, 200, Bitmap.Config.ARGB_8888)
        val c = Canvas(bmp)
        val p = Paint().apply { shader = LinearGradient(0f, 0f, 320f, 200f, Color.rgb(31, 95, 224), Color.rgb(106, 160, 255), Shader.TileMode.CLAMP) }
        c.drawRect(0f, 0f, 320f, 200f, p)
        val out = ByteArrayOutputStream()
        bmp.compress(Bitmap.CompressFormat.PNG, 100, out)
        return out.toByteArray()
    }
}

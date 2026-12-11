package dev.renandrop.app

import android.annotation.SuppressLint
import android.app.Activity
import android.app.PendingIntent
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import android.widget.Toast
import dev.renandrop.protocol.clip.LocalCopy

private val ui = Handler(Looper.getMainLooper())

private fun Context.say(r: ClipSendResult) {
    val app = applicationContext
    ui.post { Toast.makeText(app, "${r.title}. ${r.sub}", Toast.LENGTH_SHORT).show() }
}

private fun Context.sayFailure(e: Throwable) =
    say(
        ClipSendResult(
            ClipOutcome.ERROR, "Não enviado",
            if (e is OutOfMemoryError) "Sem memória para ler o conteúdo." else e.message ?: "Erro inesperado",
        ),
    )

/** Junta os resultados de vários envios (um por item) num aviso só. */
internal fun mergeSendResults(rs: List<ClipSendResult>): ClipSendResult {
    val ok = rs.filter { it.outcome != ClipOutcome.ERROR }
    if (ok.isEmpty()) return rs.firstOrNull() ?: ClipSendResult(ClipOutcome.ERROR, "Nada para enviar", "Conteúdo ignorado ou acima do limite")
    val head = ok.firstOrNull { it.outcome == ClipOutcome.SENT } ?: ok.first()
    val bad = rs.size - ok.size
    return when (bad) {
        0 -> head
        1 -> head.copy(sub = "${head.sub}. 1 item não foi enviado")
        else -> head.copy(sub = "${head.sub}. $bad itens não foram enviados")
    }
}

/**
 * Atividade transparente: o Android 10+ só deixa ler a área de transferência com uma janela em primeiro plano,
 * então o bloco e a notificação abrem esta, que lê, envia, avisa por um aviso curto e fecha.
 */
class SendClipboardActivity : Activity() {
    private var done = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        NodeService.start(this)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus || done) return
        done = true
        val ctx = applicationContext
        val clip = try {
            (getSystemService(CLIPBOARD_SERVICE) as ClipboardManager).primaryClip
        } catch (_: Exception) {
            null
        }
        Thread({
            val engine = ctx.engine
            var r: ClipIntake.Result? = null
            try {
                val cap = engine.awaitClip(6_000)?.settings()?.maxBlob ?: engine.clipMaxBytes()
                r = ClipIntake.fromClip(ctx, clip, cap)
            } catch (e: Throwable) {
                ctx.sayFailure(e)
            }
            // O conteúdo já foi lido: a janela não precisa esperar a rede (o envio segue no motor, o aviso sai pelo contexto do app).
            ui.post { if (!isFinishing) finish() }
            if (r != null) {
                try {
                    ctx.say(engine.sendCopies(listOfNotNull(r.copy), listOfNotNull(r.error)))
                } catch (e: Throwable) {
                    ctx.sayFailure(e)
                }
            }
        }, "clip-send").start()
    }
}

/** Alvo "Copiar nos aparelhos" do Compartilhar: texto, imagens e arquivos pequenos vão para a área de transferência dos outros aparelhos. */
class ShareClipActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        NodeService.start(this)
        val ctx = applicationContext
        val i = intent
        val uris = LinkedHashSet<Uri>()
        @Suppress("DEPRECATION")
        when (i?.action) {
            Intent.ACTION_SEND -> {
                val u: Uri? = if (Build.VERSION.SDK_INT >= 33) i.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java) else i.getParcelableExtra(Intent.EXTRA_STREAM)
                u?.let { uris.add(it) }
            }
            Intent.ACTION_SEND_MULTIPLE -> {
                val l: List<Uri>? = if (Build.VERSION.SDK_INT >= 33) i.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java) else i.getParcelableArrayListExtra(Intent.EXTRA_STREAM)
                l?.let { uris.addAll(it) }
            }
        }
        val text = i?.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()
        val mime = i?.type
        Thread({
            try {
                val engine = ctx.engine
                val cap = engine.awaitClip(6_000)?.settings()?.maxBlob ?: engine.clipMaxBytes()
                val results = ArrayList<ClipSendResult>()
                if (!text.isNullOrBlank() && uris.isEmpty()) results.add(engine.sendCopies(listOf(LocalCopy.text(text)), emptyList()))
                // Um item por vez: lê, envia e solta antes do próximo, para vários arquivos grandes não ficarem juntos na memória.
                for (u in uris) {
                    try {
                        val r = ClipIntake.fromUri(ctx, u, mime, cap)
                        results.add(engine.sendCopies(listOfNotNull(r.copy), listOfNotNull(r.error)))
                    } catch (e: Throwable) {
                        results.add(
                            ClipSendResult(
                                ClipOutcome.ERROR, "Não enviado",
                                if (e is OutOfMemoryError) "Sem memória para ler o conteúdo." else e.message ?: "Erro inesperado",
                            ),
                        )
                    }
                }
                ctx.say(if (results.isEmpty()) engine.sendCopies(emptyList(), listOf("Nada para enviar.")) else mergeSendResults(results))
            } catch (e: Throwable) {
                ctx.sayFailure(e)
            }
            // A atividade segue aberta até aqui: a permissão de leitura dos URIs compartilhados vale enquanto ela existe.
            ui.post { if (!isFinishing) finish() }
        }, "clip-share").start()
    }
}

/** Bloco "Copiar nos aparelhos" das Configurações rápidas: envia o que está copiado. */
class ClipTile : TileService() {
    override fun onStartListening() {
        super.onStartListening()
        qsTile?.let {
            it.state = Tile.STATE_INACTIVE
            it.label = "Enviar copiado"
            it.updateTile()
        }
    }

    @SuppressLint("StartActivityAndCollapseDeprecated")
    override fun onClick() {
        super.onClick()
        val i = Intent(this, SendClipboardActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_ANIMATION)
        if (Build.VERSION.SDK_INT >= 34) {
            startActivityAndCollapse(PendingIntent.getActivity(this, 8, i, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
        } else {
            @Suppress("DEPRECATION")
            startActivityAndCollapse(i)
        }
    }
}

package dev.renandrop.app

import android.app.Activity
import android.app.NotificationManager
import android.content.Intent
import android.graphics.Rect
import android.graphics.drawable.ColorDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView

/** Destino do "Compartilhar": uma folha na parte de baixo para escolher os aparelhos e Copiar (área de transferência) ou Enviar (arquivo). */
class ShareActivity : Activity() {
    private lateinit var engine: Engine
    private lateinit var ui: Ui
    private lateinit var panel: SendPanel
    private lateinit var sheet: LinearLayout
    private val listener: (Snapshot) -> Unit = { s ->
        panel.render(s)
        tracking?.let { ids ->
            val present = s.transfers.any { it.id in ids }
            if (present) seen = true
            // Sumiu da lista depois de aparecer (serviço parado ou reiniciado): não fica em "Preparando" para sempre.
            if (seen && !present) lost = true
            if (lost) {
                renderDelivery(Delivery(Delivery.Phase.FAILED, "Envio interrompido", "Abra o RenanDrop para ver o andamento.", 0))
            } else {
                renderDelivery(deliveryOf(ids, s.transfers))
            }
        }
    }
    /** Envios feitos por esta folha; com eles, a folha vira o acompanhamento até "Entregue". */
    private var tracking: List<String>? = null
    /** A folha já mostra o resultado (de enviar ou de copiar), não mais a escolha. */
    private var showing = false
    private var closing = false
    private var seen = false
    private var lost = false
    private lateinit var statusTitle: TextView
    private lateinit var statusDetail: TextView
    private lateinit var statusBar: ProgressBarView
    private lateinit var statusHint: TextView
    private var ready = false
    private val notice: (String) -> Unit = { ui.toast(it) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        engine = applicationContext.engine
        val dark = isDarkTheme(engine.snapshot.settings.theme, Edge.systemDark(this))
        ui = Ui(this, Palette(dark))
        window.setBackgroundDrawable(ColorDrawable(0))
        Edge.setup(window, dark)

        val staged = stagedFrom(intent)
        if (staged == null || staged.isEmpty) {
            ui.toast("Nada para enviar")
            finish()
            return
        }
        NodeService.start(this)
        NodeService.keepGrants(this, staged.uris)

        val root = FrameLayout(this).apply {
            setBackgroundColor(ui.p.scrim)
            setOnClickListener { finish() }
        }
        panel = SendPanel(ui, engine, onSent = { ids -> showDelivery(ids) }, onPairFirst = {
            startActivity(Intent(this, MainActivity::class.java).putExtra(MainActivity.EXTRA_TAB, 0))
            finish()
        }, onCopy = ::copyTo)
        sheet = ui.vbox().apply {
            background = ui.sheetShape()
            isClickable = true
            setPadding(ui.dp(20), ui.dp(16), ui.dp(20), ui.dp(16))
        }
        sheet.addView(ui.text("Compartilhar com…", 18f, bold = true))
        sheet.addView(panel.view, ui.lp(top = 8))
        val scroll = ScrollView(this).apply { overScrollMode = ScrollView.OVER_SCROLL_NEVER; addView(sheet) }
        val lp = FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM)
        root.addView(scroll, lp)

        val badge = ui.versionBadge(Rect())
        root.addView(badge)
        root.setOnApplyWindowInsetsListener { _, w ->
            val r = Edge.rect(w)
            root.setPadding(r.left, r.top, r.right, 0)
            sheet.setPadding(ui.dp(20), ui.dp(16), ui.dp(20), ui.dp(16) + r.bottom)
            (badge.layoutParams as FrameLayout.LayoutParams).setMargins(0, 0, ui.dp(10) + r.right, ui.dp(4) + r.bottom)
            badge.requestLayout()
            w
        }
        setContentView(root)
        panel.bind(staged, null)
        ready = true
    }

    /** Troca a escolha de aparelhos pelo andamento do envio: conectando, enviando, tentando de novo (com o motivo), entregue. */
    private fun showDelivery(ids: List<String>) {
        tracking = ids
        showing = true
        sheet.removeAllViews()
        statusTitle = ui.text("", 18f, bold = true).apply { accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE }
        statusDetail = ui.muted("", 13f)
        statusBar = ProgressBarView(this, ui)
        val notifies = getSystemService(NotificationManager::class.java)?.areNotificationsEnabled() == true
        statusHint = ui.muted(
            if (notifies) "Pode fechar: o envio continua e você recebe uma notificação ao entregar." else "Pode fechar: o envio continua sozinho.",
            12f,
        )
        sheet.addView(statusTitle)
        sheet.addView(statusDetail, ui.lp(top = 4))
        sheet.addView(statusBar, ui.lp(top = 12))
        sheet.addView(statusHint, ui.lp(top = 12))
        sheet.addView(ui.button("Fechar") { finish() }, ui.lp(top = 16))
        renderDelivery(deliveryOf(ids, engine.snapshot.transfers))
    }

    private fun renderDelivery(d: Delivery) {
        val delivered = d.phase == Delivery.Phase.DELIVERED
        ui.setIfChanged(statusTitle, if (delivered) "✓ ${d.title}" else d.title)
        ui.setIfChanged(statusDetail, d.detail)
        ui.visible(statusDetail, d.detail.isNotEmpty())
        statusBar.percent = d.percent
        val tone = when (d.phase) {
            Delivery.Phase.ACTIVE -> ui.p.accent
            Delivery.Phase.DELIVERED -> ui.p.ok
            Delivery.Phase.FAILED -> ui.p.bad
        }
        statusBar.color = tone
        statusTitle.setTextColor(if (d.phase == Delivery.Phase.ACTIVE) ui.p.text else tone)
        ui.visible(statusHint, d.phase == Delivery.Phase.ACTIVE)
        sheet.contentDescription = listOf(d.title, d.detail).filter { it.isNotEmpty() }.joinToString(". ")
        // Entregue: mostra a confirmação por um instante e fecha sozinha.
        if (delivered) closeSoon()
    }

    private fun closeSoon() {
        if (closing) return
        closing = true
        sheet.postDelayed({ if (!isFinishing && !isDestroyed) finish() }, 1800)
    }

    /** Copia só nos aparelhos escolhidos. Falha volta para a escolha, onde ainda dá para usar Enviar. */
    private fun copyTo(s: Staged, to: Set<String>, failed: (String) -> Unit) {
        val ctx = applicationContext
        val mime = intent.type
        Thread({
            val r = engine.copyShared(s, mime, to)
            runOnUiThread {
                when {
                    // Folha fechada ou já com outra seleção: o resultado sai num aviso curto.
                    isFinishing || isDestroyed || !panel.holds(s) -> ctx.say(r)
                    r.outcome != ClipOutcome.ERROR -> showCopied(r)
                    else -> failed("${r.title}. ${r.sub.removeSuffix(".")}. Use Enviar para mandar como arquivo.")
                }
            }
        }, "clip-share").start()
    }

    private fun showCopied(r: ClipSendResult) {
        showing = true
        sheet.removeAllViews()
        val sent = r.outcome == ClipOutcome.SENT
        sheet.addView(
            ui.text(if (sent) "✓ Copiado" else r.title, 18f, if (sent) ui.p.ok else ui.p.text, bold = true)
                .apply { accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE },
        )
        sheet.addView(ui.muted(r.sub, 13f), ui.lp(top = 4))
        sheet.addView(ui.button("Fechar") { finish() }, ui.lp(top = 16))
        if (sent && !r.partial) closeSoon()
    }

    /** Segundo compartilhamento com a folha ainda aberta: troca a seleção em vez de enviar a anterior. */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        val s = stagedFrom(intent)
        if (s == null || s.isEmpty || !ready) return
        // Folha enviando ou já mostrando um resultado: recomeça com a nova seleção (o envio anterior continua sozinho).
        if (showing || panel.sending) return recreate()
        NodeService.keepGrants(this, s.uris)
        panel.bind(s, null)
    }

    override fun onStart() {
        super.onStart()
        if (ready) {
            engine.addListener(listener)
            engine.onNotice = notice
        }
    }

    override fun onStop() {
        if (ready) {
            engine.removeListener(listener)
            if (engine.onNotice === notice) engine.onNotice = null
        }
        super.onStop()
    }

    @Suppress("DEPRECATION")
    private fun stagedFrom(i: Intent?): Staged? {
        i ?: return null
        val uris = LinkedHashSet<Uri>()
        when (i.action) {
            Intent.ACTION_SEND -> {
                val u: Uri? = if (Build.VERSION.SDK_INT >= 33) i.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java) else i.getParcelableExtra(Intent.EXTRA_STREAM)
                u?.let { uris.add(it) }
            }
            Intent.ACTION_SEND_MULTIPLE -> {
                val l: List<Uri>? = if (Build.VERSION.SDK_INT >= 33) i.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java) else i.getParcelableArrayListExtra(Intent.EXTRA_STREAM)
                l?.let { uris.addAll(it) }
            }
            else -> return null
        }
        // Link com prévia: alguns apps põem a miniatura em clipData, sem EXTRA_STREAM; o que vale é o texto.
        // Só vale para texto de verdade: foto com legenda que venha só em clipData continua sendo a foto.
        val shared = i.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()
        val textOnly = uris.isEmpty() && !shared.isNullOrBlank() && i.type?.startsWith("text/") == true
        if (!textOnly) i.clipData?.let { c -> for (k in 0 until c.itemCount) c.getItemAt(k).uri?.let { uris.add(it) } }
        // file:// daria ao app de origem acesso aos arquivos privados do RenanDrop; só content:// passa.
        uris.removeAll { it.scheme != "content" }
        val text = if (uris.isEmpty()) shared else null
        return Staged(uris.toList(), emptyList(), text)
    }
}

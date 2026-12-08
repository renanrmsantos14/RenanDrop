package dev.renandrop.app

import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.text.Spannable
import android.text.SpannableStringBuilder
import android.text.TextUtils
import android.text.style.ForegroundColorSpan
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.LinearLayout
import dev.renandrop.protocol.Direction
import dev.renandrop.protocol.TransferInfo
import dev.renandrop.protocol.TransferState

interface RowActions {
    fun pair(p: PeerRow)
    fun peerMenu(p: PeerRow)
    fun sendTo(p: PeerRow)
    fun cancel(t: TransferInfo)
    fun retry(t: TransferInfo)
    fun sendAgain(e: HistoryEntry)
    fun open(e: HistoryEntry)
    fun showFolder(e: HistoryEntry)
}

/** Estado de um aparelho no cartão: "Pronto", "Fora da rede", "Enviando 42%" ou "Toque para parear". */
fun deviceState(p: PeerRow, moving: TransferInfo?): String = when {
    !p.paired -> "Toque para parear"
    moving != null -> "${if (moving.direction == Direction.SEND) "Enviando" else "Recebendo"} ${percentOf(moving)}%"
    p.online -> "Pronto"
    else -> "Fora da rede"
}

/** Palpite pelo nome: celular ou computador (o protocolo não informa o tipo). */
fun isPhoneName(n: String): Boolean {
    val l = n.lowercase()
    return listOf("pixel", "galaxy", "iphone", "celular", "phone", "moto", "xiaomi", "redmi", "poco", "samsung").any { it in l }
}

/** Palpite para "Pastas do PC": só aparelho que parece computador e está na rede (o protocolo não diz se o PC liberou pastas). */
fun showsPcFolders(p: PeerRow): Boolean = p.online && !isPhoneName(p.name)

/** Cartão de aparelho da grade: ícone, nome e estado. Toque envia (pareado online) ou pareia; toque longo ou ⋯ abre o menu. */
class DeviceCardView(private val ui: Ui, private val act: RowActions) : RowView<PeerRow>(FrameLayout(ui.ctx)) {
    private val iconHolder = FrameLayout(ui.ctx)
    private val name = ui.text("", 15f, bold = true).apply {
        gravity = Gravity.CENTER
        maxLines = 1
        ellipsize = TextUtils.TruncateAt.END
    }
    private val state = ui.text("", 13f).apply { gravity = Gravity.CENTER; maxLines = 1; ellipsize = TextUtils.TruncateAt.END }
    private val more = ui.iconButton(Icon.MORE, "Mais opções", ui.p.muted) { item?.let { act.peerMenu(it) } }
    private var item: PeerRow? = null
    private var iconKey: String? = null

    init {
        val card = view as FrameLayout
        card.minimumHeight = ui.dp(136)
        card.isClickable = true
        card.isFocusable = true
        card.background = ui.ripple(ui.shape(ui.p.surface, 14f, ui.p.border))
        val col = ui.vbox().apply {
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(ui.dp(12), ui.dp(16), ui.dp(12), ui.dp(14))
        }
        col.addView(iconHolder, LinearLayout.LayoutParams(ui.dp(48), ui.dp(48)))
        col.addView(name, ui.lp(top = 10))
        col.addView(state, ui.lp(top = 4))
        card.addView(col, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        card.addView(more, FrameLayout.LayoutParams(ui.dp(48), ui.dp(48), Gravity.TOP or Gravity.END))
        card.setOnClickListener {
            val p = item ?: return@setOnClickListener
            when {
                !p.paired -> act.pair(p)
                p.online -> act.sendTo(p)
                else -> ui.toast("${p.name} está fora da rede")
            }
        }
        card.setOnLongClickListener {
            val p = item
            if (p != null && p.paired) act.peerMenu(p)
            p != null && p.paired
        }
    }

    /** `moving`: transferência em curso com este aparelho, se houver. */
    fun bind(item: PeerRow, moving: TransferInfo?) {
        this.item = item
        val stateText = deviceState(item, moving)
        val phone = isPhoneName(item.name)
        val active = item.online || !item.paired
        val key = "$phone|$active"
        if (key != iconKey) {
            iconKey = key
            iconHolder.removeAllViews()
            iconHolder.addView(ui.iconCircle(if (phone) Icon.PHONE else Icon.LAPTOP, 48, active), FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        }
        ui.setIfChanged(name, item.name)
        val dotColor = when {
            moving != null || (item.paired && item.online) -> ui.p.ok
            !item.paired -> ui.p.accent
            else -> ui.p.muted
        }
        val sb = SpannableStringBuilder("● $stateText")
        sb.setSpan(ForegroundColorSpan(dotColor), 0, 1, Spannable.SPAN_EXCLUSIVE_EXCLUSIVE)
        if (state.text.toString() != sb.toString()) state.text = sb
        state.setTextColor(ui.p.muted)
        view.alpha = if (item.paired && !item.online) 0.75f else 1f
        ui.visible(more, item.paired)
        view.contentDescription = "${item.name}, $stateText"
        more.contentDescription = "Mais opções de ${item.name}"
    }

    override fun bind(item: PeerRow) = bind(item, null)
}

/** Cartão tracejado "Parear / adicionar por nome ou IP". */
fun Ui.addDeviceCard(onClick: () -> Unit): View = FrameLayout(ctx).apply {
    minimumHeight = dp(136)
    isClickable = true
    isFocusable = true
    contentDescription = "Parear ou adicionar aparelho por nome ou IP"
    background = ripple(
        GradientDrawable().apply {
            setColor(Color.TRANSPARENT)
            cornerRadius = dpf(14f)
            setStroke(maxOf(1, dp(1)), p.muted, dpf(5f), dpf(4f))
        },
    )
    val col = vbox().apply { gravity = Gravity.CENTER_HORIZONTAL; setPadding(dp(12), dp(16), dp(12), dp(14)) }
    col.addView(iconCircle(Icon.PLUS, 48, false), LinearLayout.LayoutParams(dp(48), dp(48)))
    col.addView(text("Parear", 15f, bold = true).apply { gravity = Gravity.CENTER }, lp(top = 10))
    col.addView(muted("por nome ou IP", 13f).apply { gravity = Gravity.CENTER }, lp(top = 4))
    addView(col, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    setOnClickListener { onClick() }
}

/** Cabeçalho de dia em "Recentes": "HOJE", "ONTEM" ou a data. */
class DayRowView(private val ui: Ui) : RowView<Recent>(
    ui.text("", 12f, ui.p.muted, true).apply {
        letterSpacing = 0.06f
        setPadding(ui.dp(4), ui.dp(14), 0, 0)
    },
) {
    override fun bind(item: Recent) {
        if (item is Recent.Day) ui.setIfChanged(view as android.widget.TextView, item.label.uppercase())
    }
}

/**
 * Cartão de "Recentes" em dois andares. Em cima: selo do tipo, nome e a linha de sentido ("Recebido de…"). Embaixo, em
 * linha própria, o que dá para fazer: Cancelar, Abrir, Ver na pasta, Tentar de novo, Enviar de novo e Detalhes.
 */
class RecentRowView(private val ui: Ui, private val act: RowActions) : RowView<Recent>(ui.vbox().apply { layoutParams = ui.lp(top = 8) }) {
    private val badgeBox = FrameLayout(ui.ctx)
    private val badgeText = ui.text("", 11f, ui.p.accent, true).apply { gravity = Gravity.CENTER; maxLines = 1 }
    private val badgeIcon = ui.icon(Icon.FILE, ui.p.accent, 20)
    private val title = ui.text("", 15f, bold = true).apply { maxLines = 2; ellipsize = TextUtils.TruncateAt.END }
    private val line = ui.muted("", 13f).apply { maxLines = 2; ellipsize = TextUtils.TruncateAt.END }
    private val bar = ProgressBarView(ui.ctx, ui)
    private val reason = ui.text("", 13f)
    private val details = ui.muted("", 12f).apply { setTextIsSelectable(true) }
    private val actions = ui.hbox()
    private var item: Recent? = null
    private var shown: String? = null
    private var failed: Boolean? = null
    private var expanded = false

    init {
        val box = view as LinearLayout
        badgeBox.background = ui.shape(ui.p.accentSoft, 10f)
        badgeBox.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        badgeBox.addView(badgeText, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER))
        badgeBox.addView(badgeIcon, FrameLayout.LayoutParams(ui.dp(20), ui.dp(20), Gravity.CENTER))
        val top = ui.hbox().apply { gravity = Gravity.TOP }
        top.addView(badgeBox, LinearLayout.LayoutParams(ui.dp(40), ui.dp(40)))
        val col = ui.vbox().apply {
            addView(title)
            addView(line, ui.lp(top = 4))
            addView(bar, ui.lp(top = 8))
            addView(reason, ui.lp(top = 6))
            addView(details, ui.lp(top = 6))
        }
        top.addView(col, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = ui.dp(12) })
        box.addView(top)
        box.addView(actions, ui.lp(top = 4))
    }

    override fun bind(item: Recent) {
        this.item = item
        var fail: Failure? = null
        var err: String? = null
        var note: String? = null
        val key: String
        when (item) {
            is Recent.Day -> return
            is Recent.Live -> {
                val t = item.t
                setBadge(typeBadge(t.summary, t.files))
                ui.setIfChanged(title, t.summary)
                val live = !t.finished
                ui.visible(bar, live)
                bar.percent = percentOf(t)
                if (live) {
                    ui.setIfChanged(line, liveLine(t))
                    note = t.error
                    key = "cancel"
                } else {
                    fail = failureOf(t.direction, t.peerName, t.state, t.error)
                    ui.setIfChanged(line, fail.title)
                    if (t.state == TransferState.FAILED) err = t.error
                    key = "retry"
                }
            }
            is Recent.Past -> {
                val e = item.e
                setBadge(typeBadge(e.summary, e.files))
                ui.setIfChanged(title, e.summary)
                ui.visible(bar, false)
                if (e.state == TransferState.DONE) {
                    ui.setIfChanged(line, pastLine(e, item.times))
                    val received = e.dir == Direction.RECV && e.saved != null
                    key = if (received) (if (e.saved?.openUri != null) "open+show" else "show") else "none"
                } else {
                    fail = failureOf(e.dir, e.peer, e.state, e.error)
                    ui.setIfChanged(line, "${fail.title} · ${Format.time(e.ts)}")
                    if (e.state == TransferState.FAILED) err = e.error
                    key = if (e.dir == Direction.SEND) "again" else "none"
                }
            }
        }
        line.setTextColor(if (fail != null) ui.p.bad else ui.p.muted)
        val text = fail?.reason ?: note.orEmpty()
        ui.setIfChanged(reason, text)
        reason.setTextColor(if (fail != null) ui.p.text else ui.p.muted)
        ui.visible(reason, text.isNotEmpty())
        val hasDetails = !err.isNullOrBlank()
        ui.setIfChanged(details, err.orEmpty())
        if (!hasDetails) expanded = false
        ui.visible(details, expanded)
        val full = "$key|$hasDetails"
        if (full != shown) {
            shown = full
            buildActions(key, hasDetails)
        }
        if (failed != (fail != null)) {
            failed = fail != null
            // Falha: contorno avermelhado, para achar de relance o que não chegou.
            view.background = ui.shape(ui.p.surface, 14f, if (fail != null) (ui.p.bad and 0x00FFFFFF) or (0x99 shl 24) else ui.p.border)
        }
    }

    private fun buildActions(key: String, hasDetails: Boolean) {
        actions.removeAllViews()
        fun pill(label: String, primary: Boolean = false, run: () -> Unit) =
            actions.addView(ui.pill(label, primary, run), ui.lp(w = ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = ui.dp(8) })
        fun live() = (item as? Recent.Live)?.t
        fun past() = (item as? Recent.Past)?.e
        when (key) {
            "cancel" -> pill("Cancelar") { live()?.let { act.cancel(it) } }
            "retry" -> pill("Tentar de novo", true) { live()?.let { act.retry(it) } }
            "again" -> pill("Enviar de novo", true) { past()?.let { act.sendAgain(it) } }
            "open+show" -> {
                pill("Abrir") { past()?.let { act.open(it) } }
                pill("Ver na pasta") { past()?.let { act.showFolder(it) } }
            }
            "show" -> pill("Ver na pasta") { past()?.let { act.showFolder(it) } }
        }
        if (hasDetails) {
            lateinit var more: android.widget.TextView
            more = ui.button("Detalhes", Ui.Kind.TEXT) {
                expanded = !expanded
                ui.visible(details, expanded)
                more.text = if (expanded) "Ocultar detalhes" else "Detalhes"
            }.apply { setPadding(ui.dp(8), 0, ui.dp(8), 0) }
            more.text = if (expanded) "Ocultar detalhes" else "Detalhes"
            actions.addView(more)
        }
        val any = actions.childCount > 0
        ui.visible(actions, any)
        // Os botões têm 48 dp de alvo e 36 dp à vista: sobram 6 dp embaixo, que entram na conta da margem.
        view.setPadding(ui.dp(14), ui.dp(14), ui.dp(14), ui.dp(if (any) 6 else 14))
    }

    private fun setBadge(label: String?) {
        ui.setIfChanged(badgeText, label.orEmpty())
        ui.visible(badgeText, label != null)
        ui.visible(badgeIcon, label == null)
    }
}

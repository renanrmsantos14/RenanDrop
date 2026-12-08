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
    fun open(e: HistoryEntry)
    fun showFolder(e: HistoryEntry)
}

/** O que aparece em "Recentes": envio ou recebimento em andamento (ou que falhou e pode repetir) e o histórico. */
sealed interface Recent {
    val key: String

    data class Live(val t: TransferInfo) : Recent {
        override val key get() = "t:${t.id}"
    }

    data class Past(val e: HistoryEntry) : Recent {
        override val key get() = "h:${e.id}"
    }
}

/** Monta a lista "Recentes": em andamento no topo, depois o histórico (sem repetir o que já está nos dois). */
fun recentItems(s: Snapshot): List<Recent> {
    val live = s.transfers.filter { !it.finished || (it.direction == Direction.SEND && it.state != TransferState.DONE) }
    val shownIds = live.map { "${it.id}-${it.startedMs}" }.toSet()
    return live.map { Recent.Live(it) } + s.history.filter { it.id !in shownIds }.map { Recent.Past(it) }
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

/** Linha de "Recentes": em andamento (barra, %, Cancelar), falha de envio (Tentar de novo) ou histórico (Abrir, Mostrar). */
class RecentRowView(private val ui: Ui, private val act: RowActions) : RowView<Recent>(ui.card(0).apply { layoutParams = ui.lp(top = 8) }) {
    private val iconBox = FrameLayout(ui.ctx)
    private val title = ui.text("", 15f).apply { maxLines = 1; ellipsize = TextUtils.TruncateAt.END }
    private val bar = ProgressBarView(ui.ctx, ui)
    private val line = ui.muted("", 12f).apply { maxLines = 2; ellipsize = TextUtils.TruncateAt.END }
    private val error = ui.text("", 12f, ui.p.bad)
    private val actions = ui.hbox().apply { gravity = Gravity.END or Gravity.CENTER_VERTICAL }
    private var item: Recent? = null
    private var shown: String? = null
    private var iconDir: Direction? = null

    init {
        val box = view as LinearLayout
        val row = ui.hbox().apply { setPadding(ui.dp(14), ui.dp(8), ui.dp(6), ui.dp(8)) }
        row.addView(iconBox, LinearLayout.LayoutParams(ui.dp(24), ui.dp(24)))
        val col = ui.vbox().apply {
            addView(title)
            addView(bar, ui.lp(top = 6))
            addView(line, ui.lp(top = 4))
            addView(error, ui.lp(top = 4))
        }
        row.addView(col, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = ui.dp(12); marginEnd = ui.dp(4) })
        row.addView(actions)
        box.addView(row)
    }

    override fun bind(item: Recent) {
        this.item = item
        val key: String
        when (item) {
            is Recent.Live -> {
                val t = item.t
                setIcon(t.direction)
                ui.setIfChanged(title, t.summary)
                val live = !t.finished
                ui.visible(bar, live)
                bar.percent = percentOf(t)
                val parts = buildList {
                    add("${if (t.direction == Direction.SEND) "Para" else "De"} ${t.peerName}")
                    add(stateLabel(t.state))
                    if (live && t.total > 0) add("${percentOf(t)}%")
                    if (live && t.speed > 0) add(Format.speed(t.speed))
                    if (!live && t.total > 0) add(Format.bytes(t.total))
                }
                ui.setIfChanged(line, parts.joinToString(" · "))
                line.setTextColor(ui.p.muted)
                ui.setIfChanged(error, t.error ?: "")
                ui.visible(error, !t.error.isNullOrEmpty())
                key = if (live) "cancel" else "retry"
            }
            is Recent.Past -> {
                val e = item.e
                setIcon(e.dir)
                ui.setIfChanged(title, e.summary)
                ui.visible(bar, false)
                val where = e.saved?.where?.let { " · $it" } ?: ""
                val state = if (e.state == TransferState.DONE) "" else " · ${stateLabel(e.state)}"
                ui.setIfChanged(line, "${if (e.dir == Direction.SEND) "Para" else "De"} ${e.peer} · ${Format.bytes(e.bytes)} · ${Format.shortDate(e.ts)}$state$where")
                line.setTextColor(if (e.state == TransferState.DONE) ui.p.muted else ui.p.bad)
                ui.setIfChanged(error, e.error ?: "")
                ui.visible(error, !e.error.isNullOrEmpty())
                val received = e.dir == Direction.RECV && e.state == TransferState.DONE && e.saved != null
                key = if (received) (if (e.saved?.openUri != null) "open+show" else "show") else "none"
            }
        }
        if (key != shown) {
            shown = key
            actions.removeAllViews()
            fun txt(label: String, desc: String, run: () -> Unit) = actions.addView(ui.button(label, Ui.Kind.TEXT, run).apply { contentDescription = desc })
            when (key) {
                "cancel" -> txt("Cancelar", "Cancelar transferência") { (this.item as? Recent.Live)?.let { act.cancel(it.t) } }
                "retry" -> txt("Tentar de novo", "Tentar o envio de novo") { (this.item as? Recent.Live)?.let { act.retry(it.t) } }
                "open+show" -> {
                    txt("Abrir", "Abrir arquivo") { (this.item as? Recent.Past)?.let { act.open(it.e) } }
                    txt("Mostrar", "Mostrar na pasta") { (this.item as? Recent.Past)?.let { act.showFolder(it.e) } }
                }
                "show" -> txt("Mostrar", "Mostrar na pasta") { (this.item as? Recent.Past)?.let { act.showFolder(it.e) } }
            }
            ui.visible(actions, key != "none")
        }
    }

    private fun setIcon(d: Direction) {
        if (iconDir == d) return
        iconDir = d
        iconBox.removeAllViews()
        iconBox.addView(ui.icon(if (d == Direction.SEND) Icon.UP else Icon.DOWN, ui.p.muted, 24), FrameLayout.LayoutParams(ui.dp(24), ui.dp(24)))
    }
}

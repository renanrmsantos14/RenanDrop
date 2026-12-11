package dev.renandrop.app

import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.content.res.ColorStateList
import android.graphics.Color
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.CheckBox
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import dev.renandrop.protocol.Route

/** Resumo do que será enviado + escolha dos aparelhos + botão Enviar (e Copiar, no Compartilhar). Usado na tela principal e na tela de compartilhar. */
class SendPanel(
    private val ui: Ui,
    private val engine: Engine,
    /** Recebe os ids dos envios (um por aparelho) para acompanhar até a entrega. */
    private val onSent: (List<String>) -> Unit,
    private val onPairFirst: () -> Unit,
    /** Quando informados, a folha mostra "+ Arquivos" e "+ Pasta" para acrescentar itens à seleção. */
    private val onAddFiles: (() -> Unit)? = null,
    private val onAddFolder: (() -> Unit)? = null,
    /** Quando informado, mostra "Copiar" ao lado de "Enviar". Recebe os aparelhos; chama de volta com o motivo se falhar. */
    private val onCopy: ((Staged, Set<String>, (String) -> Unit) -> Unit)? = null,
) {
    val view: LinearLayout = ui.vbox()
    private val what = ui.text("", 15f, bold = true)
    private val detail = ui.muted("Lendo…", 13f)
    private val list = ui.vbox()
    private val empty = ui.vbox()
    private val error = ui.text("", 13f, ui.p.bad)
    private val send = ui.button("Enviar", Ui.Kind.PRIMARY) { doSend() }
    private val copy = ui.button("Copiar") { doCopy() }
    private val hint = ui.muted("", 12f)
    private val selected = LinkedHashSet<String>()
    private var touched = false
    var sending = false
        private set
    private var copying = false
    private var preselect: String? = null
    private var staged: Staged? = null
    private var last: Snapshot? = null
    private val rows = KeyedList<PeerRow>(list, { it.id }, { CheckRow(it) })
    private val main = Handler(Looper.getMainLooper())

    init {
        view.addView(what)
        view.addView(detail, ui.lp(top = 2))
        if (onAddFiles != null || onAddFolder != null) {
            val adds = ui.hbox()
            onAddFiles?.let { f -> adds.addView(ui.button("+ Arquivos", Ui.Kind.GHOST) { f() }, ui.lp(w = -2)) }
            onAddFolder?.let { f -> adds.addView(ui.button("+ Pasta", Ui.Kind.GHOST) { f() }, ui.lp(w = -2).apply { marginStart = ui.dp(8) }) }
            view.addView(adds, ui.lp(top = 4))
        }
        view.addView(ui.gap(10))
        view.addView(list)
        empty.addView(ui.muted("Nenhum aparelho pareado ainda."))
        empty.addView(ui.button("Parear / adicionar aparelho", Ui.Kind.SECONDARY) { onPairFirst() }, ui.lp(top = 8))
        view.addView(empty)
        view.addView(error, ui.lp(top = 8))
        if (onCopy == null) {
            view.addView(send, ui.lp(top = 12))
        } else {
            val actions = ui.hbox()
            actions.addView(copy, ui.lp(w = 0, weight = 1f))
            actions.addView(send, ui.lp(w = 0, weight = 1f).apply { marginStart = ui.dp(8) })
            view.addView(hint, ui.lp(top = 8))
            view.addView(actions, ui.lp(top = 12))
        }
        error.visibility = View.GONE
    }

    /** Define o que será enviado e, opcionalmente, o aparelho já marcado. */
    fun bind(s: Staged, preselect: String?) {
        staged = s
        this.preselect = preselect
        selected.clear()
        touched = false
        sending = false
        copying = false
        error.visibility = View.GONE
        describeStaged(s)
        last?.let { render(it) }
    }

    /** Há itens escolhidos (a folha pergunta antes de descartar). */
    val hasItems: Boolean get() = staged?.isEmpty == false

    /** A seleção mostrada ainda é esta? */
    fun holds(s: Staged): Boolean = staged === s

    /** Acrescenta itens à seleção atual, mantendo os aparelhos já marcados. */
    fun add(uris: List<Uri>, tree: Uri?) {
        val s = (staged ?: Staged(emptyList())).plus(uris, tree)
        staged = s
        error.visibility = View.GONE
        describeStaged(s)
    }

    private fun describeStaged(s: Staged) {
        what.text = when {
            s.count > 1 -> "${s.count} itens"
            s.trees.isNotEmpty() -> "Pasta"
            s.uris.isEmpty() -> "Texto"
            else -> "Arquivo"
        }
        detail.text = "Lendo…"
        val ctx = ui.ctx
        Thread {
            val d = try {
                s.describe(ctx)
            } catch (e: Exception) {
                "Não foi possível ler a seleção"
            }
            main.post { if (staged === s) detail.text = d }
        }.start()
    }

    fun render(s: Snapshot) {
        last = s
        if (!touched && selected.isEmpty()) {
            val pre = preselect?.takeIf { id -> s.peers.any { it.id == id } }
                ?: s.peers.singleOrNull { it.online }?.id
                ?: s.peers.singleOrNull()?.id
            if (pre != null) selected.add(pre)
        }
        selected.retainAll(s.peers.map { it.id }.toSet())
        rows.update(s.peers)
        ui.visible(empty, s.peers.isEmpty())
        ui.visible(list, s.peers.isNotEmpty())
        refreshButton()
    }

    private fun refreshButton() {
        val n = selected.size
        val busy = sending || copying
        if (onCopy != null) {
            val clip = last?.clip
            val choice = copyChoice(selected, clip?.devices.orEmpty(), clip?.paused == true)
            ui.setIfChanged(hint, choice.hint)
            ui.visible(hint, last?.peers?.isNotEmpty() == true)
            copy.text = if (copying) "Copiando…" else "Copiar"
            enable(copy, choice.enabled && !busy)
        }
        send.text = when {
            sending -> "Enviando…"
            onCopy != null -> "Enviar"
            n == 0 -> "Escolha um aparelho"
            n == 1 -> "Enviar para 1 aparelho"
            else -> "Enviar para $n aparelhos"
        }
        enable(send, n > 0 && !busy)
    }

    private fun enable(v: View, on: Boolean) {
        v.isEnabled = on
        v.alpha = if (on) 1f else 0.5f
    }

    private fun doCopy() {
        val s = staged ?: return
        val start = onCopy ?: return
        if (selected.isEmpty() || sending || copying) return
        copying = true
        error.visibility = View.GONE
        refreshButton()
        start(s, selected.toSet()) { err ->
            copying = false
            error.text = err
            error.visibility = View.VISIBLE
            refreshButton()
        }
    }

    private fun doSend() {
        val s = staged ?: return
        if (selected.isEmpty() || sending || copying) return
        sending = true
        error.visibility = View.GONE
        refreshButton()
        engine.send(s, selected.toList()) { err, ids ->
            sending = false
            if (err == null) onSent(ids) else {
                error.text = err
                error.visibility = View.VISIBLE
                refreshButton()
            }
        }
    }

    /** Linha de aparelho: ícone, nome, estado e caixa de seleção; a linha inteira é o alvo do toque. */
    private inner class CheckRow(item: PeerRow) : RowView<PeerRow>(ui.hbox()) {
        private var id = item.id
        private var checked = false
        private val box = CheckBox(ui.ctx).apply {
            buttonTintList = ColorStateList.valueOf(ui.p.accent)
            isClickable = false
            isFocusable = false
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        private val name = ui.text("", 15f, bold = true)
        private val sub: TextView = ui.muted("", 12f)
        private val iconHolder = FrameLayout(ui.ctx)
        private var iconKey: String? = null

        init {
            val row = view as LinearLayout
            row.minimumHeight = ui.dp(60)
            row.setPadding(ui.dp(4), ui.dp(6), ui.dp(4), ui.dp(6))
            row.isClickable = true
            row.isFocusable = true
            row.background = ui.ripple(ui.shape(Color.TRANSPARENT, 12f))
            row.addView(iconHolder, LinearLayout.LayoutParams(ui.dp(40), ui.dp(40)))
            val col = ui.vbox().apply {
                addView(name)
                addView(sub, ui.lp(top = 2))
            }
            row.addView(col, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = ui.dp(12) })
            row.addView(box)
            // TalkBack: a linha inteira é uma caixa de seleção e anuncia marcada/desmarcada.
            row.accessibilityDelegate = object : View.AccessibilityDelegate() {
                override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                    super.onInitializeAccessibilityNodeInfo(host, info)
                    info.className = CheckBox::class.java.name
                    info.isCheckable = true
                    info.isChecked = checked
                }
            }
            row.setOnClickListener {
                val v = !checked
                checked = v
                box.isChecked = v
                row.sendAccessibilityEvent(AccessibilityEvent.TYPE_VIEW_CLICKED)
                touched = true
                if (v) selected.add(id) else selected.remove(id)
                refreshButton()
            }
        }

        override fun bind(item: PeerRow) {
            id = item.id
            val key = "${isPhoneName(item.name)}|${item.online}"
            if (key != iconKey) {
                iconKey = key
                iconHolder.removeAllViews()
                iconHolder.addView(
                    ui.iconCircle(if (isPhoneName(item.name)) Icon.PHONE else Icon.LAPTOP, 40, item.online),
                    FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT),
                )
            }
            ui.setIfChanged(name, item.name)
            val st = if (item.online) "Pronto · ${routeLabel(item.route ?: Route.LAN)}" else "Fora da rede: o envio espera ele voltar"
            ui.setIfChanged(sub, st)
            view.contentDescription = "${item.name}, $st"
            checked = item.id in selected
            box.isChecked = checked
        }
    }
}

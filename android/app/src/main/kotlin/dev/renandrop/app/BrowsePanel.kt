package dev.renandrop.app

import android.content.Context
import android.view.Gravity
import android.view.View
import android.widget.LinearLayout
import android.widget.ScrollView
import dev.renandrop.protocol.RemoteEntry
import dev.renandrop.protocol.RemoteRoot

/**
 * Conteúdo do modal "Pastas do PC": lista as pastas que o PC liberou, entra nelas, busca no nível atual
 * e baixa um arquivo por vez para a pasta de recebimento (o download aparece em Transferências).
 */
class BrowsePanel(ctx: Context, private val ui: Ui, private val engine: Engine, private val peer: PeerRow, box: LinearLayout, close: () -> Unit) {
    private val crumb = ui.muted("Pastas liberadas", 13f)
    private val search = ui.input("Buscar nesta pasta")
    private val status = ui.muted("", 13f)
    private val rows = ui.vbox()
    private val up = ui.button("Voltar", Ui.Kind.GHOST) { goUp() }

    private var root: RemoteRoot? = null
    private var path = ""
    private var entries: List<RemoteEntry> = emptyList()
    private var truncated = false
    private var roots: List<RemoteRoot> = emptyList()
    private var loading = false
    private var error: String? = null
    private var seq = 0 // descarta respostas de pedidos antigos

    init {
        box.addView(crumb)
        box.addView(search, ui.lp(top = 12))
        box.addView(status, ui.lp(top = 8))
        val scroll = ScrollView(ctx).apply { overScrollMode = View.OVER_SCROLL_NEVER; addView(rows) }
        box.addView(scroll, ui.lp(h = ui.dp(320), top = 4))
        val bar = ui.hbox().apply { gravity = Gravity.END }
        bar.addView(up)
        bar.addView(ui.button("Fechar", Ui.Kind.SECONDARY) { close() }, ui.lp(w = -2).apply { marginStart = ui.dp(8) })
        box.addView(bar, ui.lp(top = 12))
        search.addTextChangedListener(object : android.text.TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) = Unit
            override fun onTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) = Unit
            override fun afterTextChanged(s: android.text.Editable?) = render()
        })
        loadRoots()
    }

    private fun begin(): Int {
        loading = true
        error = null
        roots = emptyList()
        entries = emptyList()
        truncated = false
        search.setText("")
        render()
        return ++seq
    }

    private fun loadRoots() {
        root = null
        path = ""
        val s = begin()
        engine.remoteRoots(peer.id) { r ->
            if (s != seq) return@remoteRoots
            loading = false
            r.onSuccess { roots = it }.onFailure { fail(it) }
            render()
        }
    }

    private fun open(r: RemoteRoot, p: String) {
        root = r
        path = p
        val s = begin()
        engine.remoteList(peer.id, r.id, p) { res ->
            if (s != seq) return@remoteList
            loading = false
            res.onSuccess { entries = it.entries; truncated = it.truncated }.onFailure { fail(it) }
            render()
        }
    }

    private fun fail(e: Throwable) {
        error = RemotePath.error(e)
    }

    private fun goUp() {
        val r = root ?: return
        if (path.isEmpty()) loadRoots() else open(r, RemotePath.parent(path))
    }

    private fun tap(r: RemoteRoot, e: RemoteEntry) {
        if (e.dir) return open(r, RemotePath.child(path, e.name))
        engine.pull(peer.id, r.id, RemotePath.child(path, e.name), e.size)
        ui.toast("Baixando ${e.name}. Acompanhe em Transferências.")
    }

    private fun render() {
        val r = root
        crumb.text = if (r == null) "Pastas liberadas" else RemotePath.crumb(r.name, path)
        ui.visible(up, r != null)
        val q = search.text.toString()
        // Na raiz, cada pasta liberada vira uma linha "pasta"; o toque leva o id dela (nomes podem repetir).
        val all: List<Pair<RemoteEntry, () -> Unit>> = if (r == null) {
            roots.map { x -> RemoteEntry(x.name, true, 0, 0) to { open(x, "") } }
        } else {
            entries.map { e -> e to { tap(r, e) } }
        }
        val shown = RemotePath.filter(all, q) { it.first.name }
        status.text = when {
            loading -> "Carregando…"
            error != null -> error
            all.isEmpty() && r == null -> "O PC ainda não liberou nenhuma pasta. No PC: Configurações › Pastas liberadas."
            all.isEmpty() -> "Pasta vazia."
            shown.isEmpty() -> "Nada encontrado para “${q.trim()}”."
            truncated -> "Mostrando só os primeiros ${entries.size} itens; use a busca."
            else -> ""
        }
        ui.visible(status, status.text.isNotEmpty())
        rows.removeAllViews()
        for ((e, act) in shown) rows.addView(row(e, act), ui.lp(top = 6))
    }

    private fun row(e: RemoteEntry, act: () -> Unit): View = ui.hbox().apply {
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = ui.dp(48)
        setPadding(ui.dp(12), ui.dp(6), ui.dp(8), ui.dp(6))
        background = ui.shape(ui.p.surface2, 12f, ui.p.border)
        val info = ui.vbox()
        info.addView(ui.text((if (e.dir) "📁  " else "📄  ") + e.name, 15f).apply { maxLines = 2 })
        if (!e.dir) info.addView(ui.muted(Format.bytes(e.size), 12f))
        addView(info, ui.lp(w = 0, weight = 1f))
        if (e.dir) {
            isClickable = true
            isFocusable = true
            contentDescription = "Abrir ${e.name}"
            setOnClickListener { act() }
            addView(ui.muted("›", 20f).apply { setPadding(ui.dp(8), 0, ui.dp(4), 0) })
        } else {
            addView(ui.button("Baixar", Ui.Kind.SECONDARY) { act() }.apply { contentDescription = "Baixar ${e.name}" })
        }
    }
}

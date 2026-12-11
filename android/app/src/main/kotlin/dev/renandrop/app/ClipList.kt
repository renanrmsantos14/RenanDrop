package dev.renandrop.app

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.Handler
import android.os.Looper
import android.text.TextUtils
import android.util.LruCache
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.view.accessibility.AccessibilityNodeInfo
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import dev.renandrop.protocol.TransferInfo
import dev.renandrop.protocol.clip.ClipItem
import dev.renandrop.protocol.clip.fold

/** Filtro da lista única: tudo, só o que foi copiado, ou só arquivos (enviados, recebidos e copiados). */
enum class ListFilter(val label: String, val kind: String?) {
    ALL("Tudo", null), COPIED("Copiados", null), FILES("Arquivos", "file")
}

/** `more`: há mais itens além dos mostrados ("Mostrar mais"). */
data class Unified(val items: List<Recent>, val more: Boolean)

private const val PINNED_LABEL = "Fixados"

/**
 * A lista única da tela principal: copiados e arquivos juntos, pela hora. Em andamento no topo, depois os fixados
 * e então o resto com um cabeçalho por dia. A busca sem acento e sem maiúsculas vale para os arquivos; os copiados
 * já chegam filtrados do histórico (`clips`). `limit` é o tamanho da página (sem contar fixados nem em andamento).
 */
fun unifiedItems(
    history: List<HistoryEntry>,
    transfers: List<TransferInfo>,
    clips: List<ClipItem>,
    filter: ListFilter,
    query: String,
    limit: Int,
    now: Long,
): Unified {
    val q = fold(query.trim())
    fun hit(a: String, b: String) = q.isEmpty() || fold(a).contains(q) || fold(b).contains(q)
    val files = if (filter == ListFilter.COPIED) emptyList() else recentItems(history, transfers, now)
    val live = files.filterIsInstance<Recent.Live>().filter { hit(it.t.summary, it.t.peerName) }
    val past = files.filterIsInstance<Recent.Past>().filter { hit(it.e.summary, it.e.peer) }
    val copies = if (filter == ListFilter.FILES) clips.filter { it.kind == "file" } else clips
    val pinned = copies.filter { it.pinned }
    val rest = ArrayList<Pair<Recent, Long>>()
    copies.filter { !it.pinned }.forEach { rest.add(Recent.Clip(it) to it.ts) }
    past.forEach { rest.add(it to it.e.ts) }
    rest.sortByDescending { it.second }
    val out = ArrayList<Recent>(live)
    if (pinned.isNotEmpty()) {
        out.add(Recent.Day(PINNED_LABEL))
        pinned.forEach { out.add(Recent.Clip(it)) }
    }
    var day: String? = null
    for ((r, ts) in rest.take(limit)) {
        val label = Format.dayLabel(ts, now)
        if (label != day) {
            day = label
            out.add(Recent.Day(label))
        }
        out.add(r)
    }
    return Unified(out, rest.size > limit || clips.size >= limit)
}

/** Texto de um copiado na lista: o trecho (espaços colapsados) ou o nome do arquivo. */
fun clipTitle(c: ClipItem): String = when (c.kind) {
    "text" -> (c.text ?: "").replace(Regex("\\s+"), " ").trim().take(300).ifEmpty { "(vazio)" }
    "image" -> c.name.ifEmpty { "Imagem" }
    else -> c.name.ifEmpty { "Arquivo" }
}

/** "Fixado · Este aparelho · 10:12 · 1,2 MB": origem e hora sempre; tamanho só de imagem e arquivo. */
fun clipLine(c: ClipItem, origin: String): String {
    val parts = ArrayList<String>()
    if (c.pinned) parts.add("Fixado")
    parts.add(origin)
    parts.add(Format.time(c.ts))
    if (c.kind != "text" && c.size > 0) parts.add(Format.bytes(c.size))
    return parts.joinToString(" · ")
}

/** Lê só o necessário: mede, escolhe a potência de 2 que deixa o lado menor ainda >= `px` e decodifica nessa escala. */
fun decodeReduced(bytes: ByteArray, px: Int): Bitmap? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
    if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
    var scale = 1
    while (bounds.outWidth / (scale * 2) >= px && bounds.outHeight / (scale * 2) >= px) scale *= 2
    val opts = BitmapFactory.Options().apply { inSampleSize = scale }
    return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts)
}

interface ClipRowActions {
    fun copy(c: ClipItem)

    /** Copia o texto marcado como sensível: não entra no histórico do teclado nem nas prévias do sistema. */
    fun copySensitive(c: ClipItem)
    fun pin(c: ClipItem)
    fun delete(c: ClipItem)
    fun originLabel(origin: String): String
    fun thumb(id: String, px: Int, done: (Bitmap?) -> Unit)
}

/**
 * Cartão de um copiado: ícone (ou miniatura), trecho ou nome, "origem · hora" e, embaixo, Copiar, Fixar e Apagar
 * (alvo de 48 dp, como as ações de "Recentes").
 */
class ClipRowView(private val ui: Ui, private val act: ClipRowActions) : RowView<Recent>(ui.vbox().apply { layoutParams = ui.lp(top = 8) }) {
    private val badgeBox = FrameLayout(ui.ctx)
    private val thumb = ImageView(ui.ctx).apply { scaleType = ImageView.ScaleType.CENTER_CROP; visibility = View.GONE }
    private val title = ui.text("", 15f, bold = true).apply { maxLines = 2; ellipsize = TextUtils.TruncateAt.END }
    private val line = ui.muted("", 13f).apply { maxLines = 2; ellipsize = TextUtils.TruncateAt.END }
    private val actions = ui.hbox()
    private var item: ClipItem? = null
    private var shown: String? = null
    private var icon: Icon? = null
    private var thumbId: String? = null
    private var pinnedBuilt: Boolean? = null

    init {
        val box = view as LinearLayout
        badgeBox.background = ui.shape(ui.p.accentSoft, 10f)
        badgeBox.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        badgeBox.clipToOutline = true
        badgeBox.addView(thumb, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        val top = ui.hbox().apply { gravity = Gravity.TOP }
        top.addView(badgeBox, LinearLayout.LayoutParams(ui.dp(44), ui.dp(44)))
        val col = ui.vbox().apply {
            addView(title)
            addView(line, ui.lp(top = 4))
        }
        top.addView(col, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = ui.dp(12) })
        box.addView(top)
        box.addView(actions, ui.lp(top = 4))
        view.background = ui.shape(ui.p.surface, 14f, ui.p.border)
        view.setPadding(ui.dp(14), ui.dp(14), ui.dp(14), ui.dp(6))
        // Texto: toque longo no cartão copia como sensível. O leitor de tela anuncia a ação com este nome.
        view.setOnLongClickListener {
            val c = item
            if (c != null && c.kind == "text") {
                act.copySensitive(c)
                true
            } else false
        }
        view.setAccessibilityDelegate(object : View.AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                if (item?.kind == "text") {
                    info.addAction(AccessibilityNodeInfo.AccessibilityAction(AccessibilityNodeInfo.ACTION_LONG_CLICK, "Copiar como sensível"))
                }
            }
        })
    }

    override fun bind(item: Recent) {
        val c = (item as? Recent.Clip)?.item ?: return
        val origin = act.originLabel(c.origin)
        val key = "${c.id}|${c.pinned}|${c.ts}|$origin"
        if (key == shown) return
        shown = key
        this.item = c
        view.isLongClickable = c.kind == "text"
        ui.setIfChanged(title, clipTitle(c))
        ui.setIfChanged(line, clipLine(c, origin))
        setBadge(c)
        if (pinnedBuilt != c.pinned) {
            pinnedBuilt = c.pinned
            buildActions(c.pinned)
        }
    }

    private fun setBadge(c: ClipItem) {
        val kind = when (c.kind) {
            "text" -> Icon.DOC
            "image" -> Icon.IMAGE
            else -> fileKind(c.name, 1, c.mime).icon
        }
        if (kind != icon) {
            icon = kind
            if (badgeBox.childCount > 1) badgeBox.removeViewAt(0)
            badgeBox.addView(ui.icon(kind, ui.p.accent, 22), 0, FrameLayout.LayoutParams(ui.dp(22), ui.dp(22), Gravity.CENTER))
        }
        val wantsThumb = c.kind == "image" || (c.kind == "file" && c.mime.startsWith("image/"))
        val id = if (wantsThumb) c.id else null
        if (id == thumbId) return
        thumbId = id
        thumb.setImageBitmap(null)
        ui.visible(thumb, false)
        if (id != null) {
            act.thumb(id, ui.dp(44)) { bmp ->
                if (thumbId == id && bmp != null) {
                    thumb.setImageBitmap(bmp)
                    ui.visible(thumb, true)
                }
            }
        }
    }

    private fun buildActions(pinned: Boolean) {
        actions.removeAllViews()
        fun pill(label: String, primary: Boolean = false, run: () -> Unit) =
            actions.addView(ui.pill(label, primary, run), ui.lp(w = ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = ui.dp(8) })
        pill("Copiar", true) { item?.let { act.copy(it) } }
        pill(if (pinned) "Desafixar" else "Fixar") { item?.let { act.pin(it) } }
        pill("Apagar") { item?.let { act.delete(it) } }
    }
}

/**
 * A lista única da tela principal (o mesmo desenho da janela do PC): busca, filtro Tudo / Copiados / Arquivos,
 * Pausar e Limpar, avisos (erro, pausa, falha ao ler) e os itens. O histórico dos copiados vem do banco fora da
 * thread principal, em páginas; chegou resposta velha (busca ou filtro mudou no caminho), ela é descartada.
 */
class ClipPanel(
    private val ui: Ui,
    private val engine: Engine,
    rowActions: RowActions,
    private val confirmClear: (onOk: () -> Unit) -> Unit,
) : ClipRowActions {
    val view: LinearLayout = ui.vbox()

    private val main = Handler(Looper.getMainLooper())
    private var snap: Snapshot? = null
    private var filter = ListFilter.ALL
    private var query = ""
    private var limit = PAGE
    private var clips: List<ClipItem>? = null
    private var loadFailed = false
    private var seq = 0
    private var lastRev = -1
    private var lastState = ""
    private var shownFilter: ListFilter? = null
    private var noticeKey = ""
    private var emptyKey = ""
    private val thumbs = LruCache<String, Bitmap>(40)

    private val typed: Runnable = Runnable {
        val q = search.text.toString()
        if (q != query) {
            query = q
            limit = PAGE
            reload()
        }
    }
    private val pauseBtn = ui.button("Pausar", Ui.Kind.GHOST) { togglePause() }
    private val clearBtn = ui.button("Limpar", Ui.Kind.GHOST) { confirmClear { clearAll() } }
    private val search: EditText = ui.input("Buscar copiados e arquivos").apply {
        contentDescription = "Buscar copiados e arquivos"
        imeOptions = EditorInfo.IME_ACTION_SEARCH
        addTextChangedListener(watcher { main.removeCallbacks(typed); main.postDelayed(typed, 250) })
        // Teclado aberto cobre o resultado: leva o campo para o topo visível quando o resize da janela assentar.
        setOnFocusChangeListener { v, focused -> if (focused) v.postDelayed({ scrollToTop(v) }, 300) }
        setOnEditorActionListener { v, _, _ ->
            (v.context.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager).hideSoftInputFromWindow(v.windowToken, 0)
            true
        }
    }
    private fun scrollToTop(v: View) {
        if (!v.isAttachedToWindow) return
        var p = v.parent
        while (p != null && p !is ScrollView) p = p.parent
        val sv = p as? ScrollView ?: return
        val r = android.graphics.Rect(0, 0, v.width, v.height)
        sv.offsetDescendantRectToMyCoords(v, r)
        sv.smoothScrollTo(0, maxOf(0, r.top - ui.dp(8)))
    }

    private val filterRow = ui.hbox()
    private val noticeBox = ui.vbox()
    private val emptyBox = ui.vbox().apply { gravity = Gravity.CENTER_HORIZONTAL; setPadding(0, ui.dp(28), 0, ui.dp(8)) }
    private val list = ui.vbox()
    private val moreBtn = ui.button("Mostrar mais", Ui.Kind.SECONDARY) {
        limit += PAGE
        reload()
    }
    private val keyed: KeyedList<Recent> = KeyedList(list, { it.key }, {
        when (it) {
            is Recent.Day -> DayRowView(ui)
            is Recent.Clip -> ClipRowView(ui, this)
            else -> RecentRowView(ui, rowActions)
        }
    })

    init {
        val head = ui.hbox().apply { setPadding(ui.dp(4), ui.dp(16), 0, 0) }
        head.addView(ui.text("Recentes", 14f, ui.p.muted, true), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        head.addView(pauseBtn, ui.lp(w = ViewGroup.LayoutParams.WRAP_CONTENT))
        head.addView(clearBtn, ui.lp(w = ViewGroup.LayoutParams.WRAP_CONTENT))
        view.addView(head)
        view.addView(search, ui.lp(top = 4))
        view.addView(filterRow, ui.lp(top = 4))
        view.addView(noticeBox)
        view.addView(emptyBox)
        view.addView(list)
        view.addView(moreBtn, ui.lp(w = ViewGroup.LayoutParams.WRAP_CONTENT, top = 8))
        renderFilters()
    }

    /** Chamado a cada snapshot: pede o histórico de novo só quando ele (ou o estado do canal) mudou. */
    fun render(s: Snapshot) {
        snap = s
        val cv = s.clip
        if (cv.revision != lastRev || cv.status.state != lastState) {
            lastRev = cv.revision
            lastState = cv.status.state
            reload()
        }
        rebuild()
    }

    private fun reload() {
        val mine = ++seq
        engine.clipLoad(query.trim(), filter.kind, limit) { r ->
            if (mine != seq) return@clipLoad
            val state = snap?.clip?.status?.state ?: "off"
            when {
                r != null -> {
                    clips = r
                    loadFailed = false
                }
                // Canal desligado ou com erro: não há histórico a ler, e o aviso já explica.
                state == "off" || state == "error" -> {
                    clips = emptyList()
                    loadFailed = false
                }
                else -> {
                    if (clips == null) clips = emptyList()
                    loadFailed = true
                }
            }
            rebuild()
        }
    }

    private fun rebuild() {
        val s = snap ?: return
        val cv = s.clip
        val state = cv.status.state
        val u = unifiedItems(s.history, s.transfers, clips.orEmpty(), filter, query, limit, System.currentTimeMillis())
        keyed.update(u.items)
        val has = u.items.isNotEmpty()
        // Sem nada, sem filtro, sem busca e com o canal desligado: a tela fica só com os aparelhos.
        ui.visible(view, has || filter != ListFilter.ALL || query.isNotBlank() || state != "off")
        val canPause = state == "active" || state == "paused" || cv.paused
        ui.visible(pauseBtn, canPause)
        ui.setIfChanged(pauseBtn, if (cv.paused) "Retomar" else "Pausar")
        pauseBtn.contentDescription = if (cv.paused) "Retomar a área de transferência" else "Pausar a área de transferência"
        ui.visible(clearBtn, u.items.any { it is Recent.Past || (it is Recent.Live && it.t.finished) || (it is Recent.Clip && !it.item.pinned) })
        ui.visible(moreBtn, u.more)
        renderNotices(s)
        renderEmpty(has, state)
    }

    private class Note(val text: String, val bad: Boolean, val action: String?, val run: () -> Unit) {
        var action2: String? = null
        var run2: () -> Unit = {}
    }

    private val prefs = ui.ctx.getSharedPreferences("clip_ui", Context.MODE_PRIVATE)
    private var legacyAt = 0L
    private var legacyHere = false

    /** O RenanClip antigo continua instalado? Consulta o sistema no máximo a cada 5 s. */
    private fun legacyInstalled(): Boolean {
        val now = System.currentTimeMillis()
        if (now - legacyAt > 5_000) {
            legacyAt = now
            legacyHere = try {
                @Suppress("DEPRECATION")
                ui.ctx.packageManager.getPackageInfo(LEGACY_PACKAGE, 0)
                true
            } catch (_: PackageManager.NameNotFoundException) {
                false
            } catch (_: Exception) {
                false
            }
        }
        return legacyHere
    }

    private fun openLegacyDetails() {
        try {
            ui.ctx.startActivity(
                Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, android.net.Uri.parse("package:$LEGACY_PACKAGE"))
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        } catch (_: Exception) {
            ui.toast("Não foi possível abrir os detalhes do app")
        }
    }

    private fun renderNotices(s: Snapshot) {
        val cv = s.clip
        val state = cv.status.state
        val notes = ArrayList<Note>()
        if (state == "error") {
            val why = cv.status.error?.let { ": ${it.trimEnd('.')}" }.orEmpty()
            notes.add(Note("A área de transferência não abriu$why. O envio de arquivos segue funcionando.", true, "Tentar de novo") { engine.clipRetry() })
        } else if (state == "off" && s.running && !s.starting) {
            notes.add(Note("A área de transferência ainda não está ativa. O envio de arquivos segue funcionando.", false, null) {})
        }
        if (cv.paused) notes.add(Note("Pausada: nada é copiado, enviado nem recebido. Use Retomar para voltar.", false, null) {})
        cv.status.warning?.let { notes.add(Note(it, false, null) {}) }
        if (loadFailed) notes.add(Note("Não deu para ler o histórico dos copiados.", true, "Tentar de novo") { reload() })
        if (!prefs.getBoolean(LEGACY_DISMISSED, false) && legacyInstalled()) {
            notes.add(
                Note(
                    "O RenanClip antigo ainda está instalado. O RenanDrop já faz o que ele fazia: pode desinstalar.", false,
                    "Entendi", { prefs.edit().putBoolean(LEGACY_DISMISSED, true).apply(); renderNotices(s) },
                ).apply {
                    action2 = "Abrir detalhes do app"
                    run2 = { openLegacyDetails() }
                },
            )
        }
        val key = notes.joinToString("|") { "${it.bad}:${it.text}:${it.action}:${it.action2}" }
        if (key == noticeKey) return
        noticeKey = key
        noticeBox.removeAllViews()
        for (n in notes) {
            val box = ui.vbox().apply {
                background = ui.shape(ui.p.surface, 12f, if (n.bad) ui.p.bad else ui.p.warn)
                setPadding(ui.dp(14), ui.dp(12), ui.dp(14), ui.dp(if (n.action != null) 4 else 12))
                // Quem usa leitor de tela ouve o aviso quando ele aparece.
                accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
            }
            box.addView(ui.text(n.text, 14f))
            val label = n.action
            val label2 = n.action2
            if (label != null) {
                val buttons = ui.hbox()
                buttons.addView(ui.button(label, Ui.Kind.TEXT) { n.run() }, ui.lp(w = ViewGroup.LayoutParams.WRAP_CONTENT))
                if (label2 != null) buttons.addView(ui.button(label2, Ui.Kind.TEXT) { n.run2() }, ui.lp(w = ViewGroup.LayoutParams.WRAP_CONTENT))
                box.addView(buttons, ui.lp(top = 4))
            }
            noticeBox.addView(box, ui.lp(top = 8))
        }
    }

    private fun renderEmpty(has: Boolean, state: String) {
        val key: String
        val head: String
        val sub: String
        when {
            has || loadFailed -> {
                ui.visible(emptyBox, false)
                emptyKey = ""
                return
            }
            clips == null && (state == "active" || state == "paused") -> {
                key = "load"
                head = "Carregando…"
                sub = ""
            }
            query.isNotBlank() -> {
                key = "q:$query"
                head = "Nada encontrado para “${query.trim()}”"
                sub = "Confira a escrita ou troque o filtro."
            }
            filter == ListFilter.COPIED -> {
                key = "copied"
                head = "Nada copiado ainda"
                sub = "O que você copiar aqui, ou nos aparelhos com a área de transferência ligada, aparece nesta lista."
            }
            filter == ListFilter.FILES -> {
                key = "files"
                head = "Nenhum arquivo ainda"
                sub = "Os arquivos enviados e recebidos aparecem aqui."
            }
            else -> {
                key = "all"
                head = "Nada por aqui ainda"
                sub = "O que você copiar e os arquivos enviados ou recebidos aparecem aqui."
            }
        }
        ui.visible(emptyBox, true)
        if (key == emptyKey) return
        emptyKey = key
        emptyBox.removeAllViews()
        emptyBox.addView(ui.text(head, 16f, bold = true).apply { gravity = Gravity.CENTER })
        if (sub.isNotEmpty()) emptyBox.addView(ui.muted(sub, 14f).apply { gravity = Gravity.CENTER }, ui.lp(top = 6))
        if (key.startsWith("q:")) {
            emptyBox.addView(
                ui.button("Limpar busca", Ui.Kind.SECONDARY) {
                    search.setText("")
                    main.removeCallbacks(typed)
                    query = ""
                    limit = PAGE
                    reload()
                },
                ui.lp(w = ViewGroup.LayoutParams.WRAP_CONTENT, top = 12),
            )
        }
    }

    private fun renderFilters() {
        if (shownFilter == filter) return
        shownFilter = filter
        filterRow.removeAllViews()
        for (f in ListFilter.entries) {
            val sel = f == filter
            val pill = ui.pill(f.label, sel) { setFilter(f) }
            pill.contentDescription = if (sel) "${f.label}, selecionado" else f.label
            filterRow.addView(pill, ui.lp(w = ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = ui.dp(8) })
        }
    }

    private fun setFilter(f: ListFilter) {
        if (f == filter) return
        filter = f
        limit = PAGE
        renderFilters()
        rebuild()
        reload()
    }

    private fun togglePause() {
        val paused = snap?.clip?.paused ?: return
        engine.clipSetPaused(!paused) { err -> err?.let { ui.toast(it) } }
    }

    private fun clearAll() {
        engine.clearFinished()
        engine.clearHistory()
        engine.clipClear { reload() }
    }

    // ───────────── Ações de um copiado ─────────────

    override fun copy(c: ClipItem) {
        engine.clipCopy(c.id) { r ->
            ui.toast(
                when (r) {
                    ClipCopyResult.OK -> "Copiado"
                    ClipCopyResult.GONE -> "Esse item não existe mais"
                    ClipCopyResult.FAILED -> "Não deu para copiar. Tente de novo."
                },
            )
        }
    }

    override fun copySensitive(c: ClipItem) {
        engine.clipCopy(c.id, sensitive = true) { r ->
            ui.toast(
                when (r) {
                    ClipCopyResult.OK -> "Copiado como sensível."
                    ClipCopyResult.GONE -> "Esse item não existe mais"
                    ClipCopyResult.FAILED -> "Não deu para copiar. Tente de novo."
                },
            )
        }
    }

    override fun pin(c: ClipItem) {
        engine.clipPin(c.id, !c.pinned)
    }

    override fun delete(c: ClipItem) {
        engine.clipDelete(c.id)
    }

    override fun originLabel(origin: String): String {
        val s = snap
        if (s == null || origin.isEmpty()) return "Outro aparelho"
        if (origin == s.clip.selfId) return "Este aparelho"
        return s.clip.devices.firstOrNull { it.id == origin }?.name
            ?: (s.peers + s.nearby).firstOrNull { it.id == origin }?.name
            ?: "Outro aparelho"
    }

    override fun thumb(id: String, px: Int, done: (Bitmap?) -> Unit) {
        val hit = thumbs.get(id)
        if (hit != null) {
            done(hit)
            return
        }
        engine.clipThumb(id, px) { b ->
            if (b != null) thumbs.put(id, b)
            done(b)
        }
    }

    private companion object {
        const val PAGE = 50
        const val LEGACY_PACKAGE = "app.renanclip"
        const val LEGACY_DISMISSED = "legacy_notice_dismissed"
    }
}

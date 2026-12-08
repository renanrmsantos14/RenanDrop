package dev.renandrop.app

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Rect
import android.graphics.drawable.ColorDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.text.Spannable
import android.text.SpannableStringBuilder
import android.text.style.ForegroundColorSpan
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import dev.renandrop.protocol.TransferInfo
import dev.renandrop.protocol.TransferState

class MainActivity : Activity(), RowActions {
    private lateinit var engine: Engine
    private lateinit var ui: Ui
    private lateinit var themeKey: ThemeMode
    private lateinit var root: FrameLayout
    private lateinit var overlay: Overlay
    private lateinit var main: LinearLayout
    private lateinit var content: LinearLayout
    private lateinit var scroll: ScrollView
    private lateinit var badge: TextView
    private lateinit var fab: View
    private var insets = Rect()
    private var snap: Snapshot? = null

    // cabeçalho
    private lateinit var status: TextView
    private lateinit var tsChip: TextView

    // enviar
    private lateinit var sendPanel: SendPanel
    private var sheetLayer: Overlay.Layer? = null
    private var pickTarget: String? = null

    /** A próxima escolha de arquivo/pasta acrescenta à folha "Enviar para…" aberta, em vez de iniciar um envio. */
    private var addingToSheet = false

    // pedidos pendentes
    private lateinit var pendingCard: LinearLayout

    // atualização do app
    private lateinit var updateCard: LinearLayout
    private lateinit var updateTitle: TextView
    private lateinit var updateButton: TextView
    private var pairLayer: Overlay.Layer? = null
    private var pairKey: String? = null
    private var offerLayer: Overlay.Layer? = null
    private var offerKey: String? = null
    private val dismissed = HashSet<String>()

    // grade de aparelhos
    private lateinit var gridTitle: TextView
    private lateinit var gridBox: LinearLayout
    private lateinit var addCard: View
    private lateinit var emptyState: View
    private val cards = LinkedHashMap<String, DeviceCardView>()
    private var gridViews: List<View> = emptyList()

    // recentes
    private lateinit var recentList: KeyedList<Recent>
    private lateinit var recentBox: LinearLayout
    private lateinit var clearRecent: TextView

    // ajustes
    private var settingsLayer: Overlay.Layer? = null
    private var onFolderPicked: ((String, String) -> Unit)? = null

    private val listener: (Snapshot) -> Unit = { onSnapshot(it) }
    private val notice: (String) -> Unit = { ui.toast(it) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        engine = applicationContext.engine
        val st = engine.snapshot.settings
        themeKey = st.theme
        val dark = isDarkTheme(st.theme, Edge.systemDark(this))
        ui = Ui(this, Palette(dark))
        window.setBackgroundDrawable(ColorDrawable(ui.p.bg))
        Edge.setup(window, dark)
        build()
        NodeService.start(this)
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
        }
        handleIntent(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIntent(intent)
    }

    private fun handleIntent(i: Intent?) {
        i ?: return
        if (i.hasExtra(EXTRA_TAB)) {
            // Vindo de uma notificação: volta ao topo e reabre pedidos que estavam dispensados.
            scroll.scrollTo(0, 0)
            dismissed.clear()
            snap?.let { syncAsk(it) }
            i.removeExtra(EXTRA_TAB)
        }
        if (i.getBooleanExtra(EXTRA_SEND, false)) {
            i.removeExtra(EXTRA_SEND)
            root.post { chooseWhatToSend() }
        }
    }

    override fun onStart() {
        super.onStart()
        if (!NodeService.active) NodeService.start(this)
        engine.onNotice = notice
        engine.addListener(listener)
        Updater.onChange = { showUpdate(it) }
        Updater.onError = { ui.toast(it) }
        showUpdate(Updater.state)
        Updater.check()
    }

    override fun onStop() {
        engine.removeListener(listener)
        Updater.onChange = null
        Updater.onError = null
        if (engine.onNotice === notice) engine.onNotice = null
        super.onStop()
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        if (!overlay.back()) {
            @Suppress("DEPRECATION")
            super.onBackPressed()
        }
    }

    // ───────────── Construção da tela ─────────────

    private fun build() {
        val p = ui.p
        root = FrameLayout(this)
        main = ui.vbox()
        overlay = Overlay(ui, root)

        // Cabeçalho: nome, "Visível como", Ajustes
        val header = ui.hbox().apply { setPadding(ui.dp(20), ui.dp(12), ui.dp(8), ui.dp(4)) }
        status = chip(ui.p.muted)
        tsChip = chip(ui.p.warn, ui.shape((ui.p.warn and 0x00FFFFFF) or 0x29000000, 99f)).apply {
            text = "Só rede local"
            ellipsize = null
            setOnClickListener { snap?.let { ui.toast(tailscaleText(it.tailscale)) } }
            visibility = View.GONE
        }
        val chips = ui.hbox().apply {
            // Peso só no status: se faltar espaço, o nome é que encolhe e o aviso aparece inteiro.
            addView(status, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            addView(tsChip, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginStart = ui.dp(6) })
        }
        val titles = ui.vbox().apply {
            addView(ui.text("RenanDrop", 24f, bold = true))
            addView(chips, ui.lp(w = ViewGroup.LayoutParams.WRAP_CONTENT, top = 6))
        }
        header.addView(titles, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        header.addView(ui.iconButton(Icon.GEAR, "Ajustes") { openSettings() })
        main.addView(header)

        scroll = ScrollView(this).apply {
            isFillViewport = true
            clipToPadding = false
            overScrollMode = View.OVER_SCROLL_NEVER
        }
        content = ui.vbox().apply { setPadding(ui.dp(16), ui.dp(4), ui.dp(16), ui.dp(112)) }
        scroll.addView(content, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        // Puxar para atualizar chama a busca de novo (no lugar do botão "Procurar de novo").
        main.addView(PullRefresh(ui, scroll) { engine.rescan() }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        root.addView(main, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))

        // Pedido esperando resposta
        pendingCard = ui.card(14).apply {
            background = ui.shape(p.surface, 14f, p.accent)
            addView(ui.text("Há um pedido esperando a sua resposta", 14f, bold = true))
            addView(ui.button("Responder", Ui.Kind.PRIMARY) {
                dismissed.clear()
                snap?.let { syncAsk(it) }
            }, ui.lp(top = 10))
            visibility = View.GONE
        }
        content.addView(pendingCard, ui.lp(top = 8))

        // Versão nova do app
        // Uma linha só: título e botão, para não empurrar a tela para baixo.
        updateCard = ui.hbox().apply {
            gravity = Gravity.CENTER_VERTICAL
            setPadding(ui.dp(14), ui.dp(8), ui.dp(8), ui.dp(8))
            background = ui.shape(p.surface, 16f, p.accent)
            updateTitle = ui.text("", 14f, bold = true).apply { maxLines = 2 }
            addView(updateTitle, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            updateButton = ui.button("Atualizar", Ui.Kind.PRIMARY) { startUpdate() }
            addView(updateButton, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginStart = ui.dp(10) })
            visibility = View.GONE
        }
        content.addView(updateCard, ui.lp(top = 8))

        // Grade de aparelhos
        gridTitle = ui.text("Aparelhos", 14f, p.muted, true).apply { setPadding(ui.dp(4), ui.dp(16), 0, ui.dp(8)) }
        content.addView(gridTitle)
        gridBox = ui.vbox()
        content.addView(gridBox)
        addCard = ui.addDeviceCard { openAddRemote() }
        emptyState = ui.vbox().apply {
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(0, ui.dp(24), 0, 0)
            addView(RadarView(this@MainActivity, ui), LinearLayout.LayoutParams(ui.dp(168), ui.dp(168)))
            addView(ui.text("Procurando aparelhos", 18f, bold = true).apply { gravity = Gravity.CENTER }, ui.lp(top = 12))
            addView(ui.muted("Abra o RenanDrop no outro aparelho, na mesma rede Wi\u2011Fi.", 14f).apply { gravity = Gravity.CENTER }, ui.lp(top = 6))
            addView(ui.button("Parear por nome ou IP", Ui.Kind.SECONDARY) { openAddRemote() }, ui.lp(w = ViewGroup.LayoutParams.WRAP_CONTENT, top = 20))
        }
        content.addView(emptyState)

        // Recentes: em andamento no topo, histórico abaixo, "Limpar" no fim
        recentBox = ui.vbox()
        content.addView(recentBox)
        recentBox.addView(ui.text("Recentes", 14f, p.muted, true).apply { setPadding(ui.dp(4), ui.dp(24), 0, ui.dp(2)) })
        val list = ui.vbox()
        recentBox.addView(list)
        recentList = KeyedList(list, { it.key }, { RecentRowView(ui, this) })
        clearRecent = ui.button("Limpar", Ui.Kind.GHOST) {
            confirm("Limpar os recentes?", "Isso apaga só a lista. Os arquivos recebidos continuam na pasta.", "Limpar", true) {
                engine.clearFinished()
                engine.clearHistory()
            }
        }
        recentBox.addView(clearRecent, ui.lp(w = ViewGroup.LayoutParams.WRAP_CONTENT, top = 8))

        // Botão flutuante "Enviar arquivos"
        fab = ui.hbox().apply {
            gravity = Gravity.CENTER
            minimumHeight = ui.dp(56)
            setPadding(ui.dp(20), 0, ui.dp(22), 0)
            background = ui.ripple(ui.shape(p.accent, 28f))
            elevation = ui.dpf(6f)
            isClickable = true
            isFocusable = true
            contentDescription = "Enviar"
            addView(ui.icon(Icon.SEND, p.onAccent, 22))
            addView(ui.text("Enviar", 15f, p.onAccent, true), LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginStart = ui.dp(10) })
            setOnClickListener { chooseWhatToSend() }
        }
        root.addView(fab, FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ui.dp(56), Gravity.BOTTOM or Gravity.END).apply { setMargins(0, 0, ui.dp(16), ui.dp(16)) })

        badge = ui.versionBadge(insets, Gravity.BOTTOM or Gravity.START)
        root.addView(badge)

        sendPanel = SendPanel(
            ui, engine, onSent = ::sent,
            onPairFirst = {
                closeSheet()
                openAddRemote()
            },
            onAddFiles = { pickFiles(null, add = true) },
            onAddFolder = { pickFolder(null, add = true) },
        )

        root.setOnApplyWindowInsetsListener { _, w ->
            insets = Edge.rect(w)
            main.setPadding(insets.left, insets.top, insets.right, 0)
            content.setPadding(ui.dp(16), ui.dp(4), ui.dp(16), ui.dp(112) + insets.bottom)
            overlay.setInsets(insets)
            (fab.layoutParams as FrameLayout.LayoutParams).setMargins(0, 0, ui.dp(16) + insets.right, ui.dp(16) + insets.bottom)
            fab.requestLayout()
            (badge.layoutParams as FrameLayout.LayoutParams).setMargins(ui.dp(10) + insets.left, 0, 0, ui.dp(4) + insets.bottom)
            badge.requestLayout()
            w
        }
        setContentView(root)
    }

    /** Etiqueta arredondada do cabeçalho. */
    private fun chip(color: Int, bg: android.graphics.drawable.Drawable = ui.shape(ui.p.surface2, 99f)): TextView = ui.text("", 12f, color).apply {
        setPadding(ui.dp(10), ui.dp(5), ui.dp(10), ui.dp(5))
        background = bg
        maxLines = 1
        ellipsize = android.text.TextUtils.TruncateAt.END
    }

    private fun showUpdate(s: Updater.State) {
        val (title, button, enabled) = when (s) {
            is Updater.State.Idle -> { ui.visible(updateCard, false); return }
            is Updater.State.Available -> Triple("Versão ${s.version} disponível", "Atualizar", true)
            is Updater.State.Downloading -> Triple("Baixando a versão ${s.version}", "Baixando… ${s.percent}%", false)
            is Updater.State.Installing -> Triple("Instalando a versão ${s.version}", "Abrindo o instalador…", false)
        }
        ui.setIfChanged(updateTitle, title)
        ui.setIfChanged(updateButton, button)
        updateButton.isEnabled = enabled
        updateButton.alpha = if (enabled) 1f else 0.6f
        ui.visible(updateCard, true)
    }

    private fun startUpdate() {
        if (!packageManager.canRequestPackageInstalls()) {
            ui.toast("Permita instalar apps do RenanDrop e toque em Atualizar de novo")
            try {
                startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:$packageName")))
            } catch (_: Exception) {
                ui.toast("Não foi possível abrir a permissão de instalar apps")
            }
            return
        }
        val active = engine.snapshot.active
        if (active > 0) {
            confirm(
                "Atualizar agora?",
                "Há $active transferência(s) em andamento. Elas serão interrompidas; os envios podem ser retomados depois.",
                "Atualizar mesmo assim", false,
            ) { Updater.install(this) }
        } else Updater.install(this)
    }

    // ───────────── Atualização por snapshot ─────────────

    private fun onSnapshot(s: Snapshot) {
        if (s.settings.theme != themeKey) {
            recreate()
            return
        }
        for (d in deliveries.finished(s.transfers)) announce(d)
        snap = s
        showStatus(s)
        updateGrid(s)
        ui.visible(tsChip, s.tailscale != TailscaleStatus.OK)
        val recents = recentItems(s)
        recentList.update(recents)
        ui.visible(recentBox, recents.isNotEmpty())
        ui.visible(clearRecent, recents.any { it is Recent.Past || (it is Recent.Live && it.t.finished) })
        if (sheetLayer != null) sendPanel.render(s)
        syncAsk(s)
    }

    private fun showStatus(s: Snapshot) {
        val sb = SpannableStringBuilder()
        when {
            s.error != null -> sb.append(s.error)
            s.starting -> sb.append("Iniciando…")
            !s.running -> sb.append("Serviço parado")
            else -> {
                sb.append("● ${s.settings.deviceName} · ${s.port}")
                sb.setSpan(ForegroundColorSpan(ui.p.ok), 0, 1, Spannable.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
        }
        if (status.text.toString() != sb.toString()) status.text = sb
        status.setTextColor(if (s.error != null) ui.p.bad else ui.p.muted)
    }

    /** Grade de 2 colunas: pareados, depois encontrados, depois o cartão de parear. Os cartões são reaproveitados (um toque não se perde com o progresso). */
    private fun updateGrid(s: Snapshot) {
        val peers = (s.peers + s.nearby).distinctBy { it.id }
        val moving = HashMap<String, TransferInfo>()
        for (t in s.transfers) if (t.state == TransferState.SENDING || t.state == TransferState.RECEIVING) moving.putIfAbsent(t.peerId, t)
        for (id in cards.keys.filter { k -> peers.none { it.id == k } }) cards.remove(id)
        val views = ArrayList<View>()
        for (p in peers) {
            val card = cards.getOrPut(p.id) { DeviceCardView(ui, this) }
            card.bind(p, moving[p.id])
            views.add(card.view)
        }
        if (peers.isNotEmpty()) views.add(addCard)
        if (views != gridViews) {
            gridViews = views
            gridBox.removeAllViews()
            views.forEach { (it.parent as? ViewGroup)?.removeView(it) }
            views.chunked(2).forEachIndexed { i, pair ->
                val row = ui.hbox().apply { gravity = Gravity.TOP }
                pair.forEachIndexed { k, v ->
                    row.addView(v, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { if (k == 0) marginEnd = ui.dp(5) else marginStart = ui.dp(5) })
                }
                if (pair.size == 1) row.addView(View(this), LinearLayout.LayoutParams(0, 1, 1f).apply { marginStart = ui.dp(5) })
                gridBox.addView(row, ui.lp(top = if (i == 0) 0 else 10))
            }
        }
        ui.visible(emptyState, peers.isEmpty())
        ui.visible(gridTitle, peers.isNotEmpty())
        ui.visible(gridBox, peers.isNotEmpty())
    }

    // ───────────── Enviar ─────────────

    /** Botão flutuante: pergunta se vai enviar arquivos ou uma pasta (a pasta também vai para vários aparelhos). */
    private fun chooseWhatToSend() {
        var layer: Overlay.Layer? = null
        val close = { layer?.let { overlay.close(it) }; Unit }
        val box = ui.vbox().apply {
            background = ui.sheetShape()
            setPadding(ui.dp(20), ui.dp(16), ui.dp(20), ui.dp(12))
        }
        box.addView(ui.text("O que enviar?", 18f, bold = true))
        box.addView(ui.gap(8))
        box.addView(ui.menuRow(Icon.SEND, "Arquivos") { close(); pickFiles(null) }, ui.lp(top = 4))
        box.addView(ui.menuRow(Icon.FOLDER, "Pasta") { close(); pickFolder(null) }, ui.lp(top = 4))
        layer = overlay.sheet(box) { close() }
    }

    private fun pickFiles(target: String?, add: Boolean = false) {
        pickTarget = target
        addingToSheet = add
        val i = Intent(Intent.ACTION_OPEN_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType("*/*")
            .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
        try {
            startActivityForResult(i, REQ_FILES)
        } catch (_: Exception) {
            ui.toast("Não foi possível abrir o seletor de arquivos")
        }
    }

    private fun pickFolder(target: String?, add: Boolean = false) {
        pickTarget = target
        addingToSheet = add
        try {
            startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), REQ_TREE_SEND)
        } catch (_: Exception) {
            ui.toast("Não foi possível abrir o seletor de pastas")
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        @Suppress("DEPRECATION")
        super.onActivityResult(requestCode, resultCode, data)
        val adding = addingToSheet
        addingToSheet = false
        if (resultCode != RESULT_OK || data == null) return
        when (requestCode) {
            REQ_FILES -> {
                val uris = ArrayList<Uri>()
                data.clipData?.let { c -> for (k in 0 until c.itemCount) uris.add(c.getItemAt(k).uri) }
                if (uris.isEmpty()) data.data?.let { uris.add(it) }
                if (uris.isNotEmpty()) {
                    NodeService.keepGrants(this, uris)
                    if (adding && sheetLayer != null) sendPanel.add(uris, null) else deliver(Staged(uris), pickTarget)
                }
            }
            REQ_TREE_SEND -> data.data?.let {
                NodeService.keepGrants(this, listOf(it))
                if (adding && sheetLayer != null) sendPanel.add(emptyList(), it) else deliver(Staged(emptyList(), listOf(it)), pickTarget)
            }
            REQ_TREE_SETTINGS -> data.data?.let {
                persist(it, true)
                val name = try { SendBuilder.treeName(contentResolver, it) } catch (_: Exception) { "Pasta escolhida" }
                onFolderPicked?.invoke(it.toString(), name)
            }
        }
    }

    private fun persist(uri: Uri, write: Boolean) {
        try {
            contentResolver.takePersistableUriPermission(
                uri, Intent.FLAG_GRANT_READ_URI_PERMISSION or if (write) Intent.FLAG_GRANT_WRITE_URI_PERMISSION else 0,
            )
        } catch (_: Exception) {
        }
    }

    /** Com aparelho escolhido no cartão, envia direto; senão abre a folha "Enviar para…". */
    private fun deliver(s: Staged, target: String?) {
        if (target == null) return openSendSheet(s)
        engine.send(s, listOf(target)) { err, ids -> if (err != null) ui.toast(err) else sent(ids) }
    }

    private fun openSendSheet(s: Staged) {
        sendPanel.bind(s, null)
        snap?.let { sendPanel.render(it) }
        if (sheetLayer != null) return
        (sendPanel.view.parent as? ViewGroup)?.removeView(sendPanel.view)
        val box = ui.vbox().apply {
            background = ui.sheetShape()
            setPadding(ui.dp(20), ui.dp(16), ui.dp(20), ui.dp(16))
        }
        val top = ui.hbox()
        top.addView(ui.text("Enviar para…", 18f, bold = true), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        top.addView(ui.iconButton(Icon.CLOSE, "Fechar", ui.p.muted) { askCloseSheet() })
        box.addView(top)
        box.addView(sendPanel.view, ui.lp(top = 4))
        box.addView(ui.button("Cancelar", Ui.Kind.GHOST) { closeSheet() }, ui.lp(top = 4))
        sheetLayer = overlay.sheet(ScrollView(this).apply { overScrollMode = View.OVER_SCROLL_NEVER; addView(box) }) { askCloseSheet() }
    }

    /** Fora, X e Voltar: com itens escolhidos, pergunta antes de descartar. "Cancelar" descarta direto. */
    private fun askCloseSheet() {
        if (sendPanel.hasItems) {
            confirmDiscard("Descartar os itens?", "Os itens escolhidos para enviar serão tirados da lista.", "Continuar") { closeSheet() }
        } else {
            closeSheet()
        }
    }

    private fun closeSheet() {
        sheetLayer?.let { overlay.close(it) }
        sheetLayer = null
    }

    private fun sent(ids: List<String>) {
        closeSheet()
        scroll.smoothScrollTo(0, 0)
        deliveries.track(ids)
        ui.toast("Enviando… avisamos quando for entregue")
    }

    /** Fim de um envio feito por esta tela: confirma a entrega (o receptor gravou tudo) ou diz por que falhou. */
    private fun announce(d: Delivery) {
        val msg = if (d.phase == Delivery.Phase.DELIVERED) "✓ ${d.title}" else listOf(d.title, d.detail).filter { it.isNotBlank() }.joinToString(": ")
        ui.toast(msg)
    }

    // ───────────── Ações das linhas ─────────────

    override fun pair(p: PeerRow) {
        engine.pair(p.id)
        ui.toast("Pareando com ${p.name}…")
    }

    override fun sendTo(p: PeerRow) = pickFiles(p.id)

    override fun cancel(t: TransferInfo) = engine.cancel(t.id)

    override fun retry(t: TransferInfo) = engine.retry(t.id)

    override fun open(e: HistoryEntry) {
        if (!Opener.launch(this, Opener.open(e.saved))) ui.toast("Nenhum app consegue abrir este arquivo")
    }

    override fun showFolder(e: HistoryEntry) {
        if (!Opener.launch(this, Opener.folder(e.saved), Opener.downloads())) ui.toast("Não foi possível abrir a pasta")
    }

    /** Menu do aparelho (toque longo ou ⋯): folha com as ações. */
    override fun peerMenu(p: PeerRow) {
        var layer: Overlay.Layer? = null
        val close = { layer?.let { overlay.close(it) }; Unit }
        val box = ui.vbox().apply {
            background = ui.sheetShape()
            setPadding(ui.dp(20), ui.dp(16), ui.dp(20), ui.dp(12))
        }
        box.addView(ui.text(p.name, 18f, bold = true))
        box.addView(ui.muted(if (p.online) "Pronto · ${routeLabel(p.route)}" else "Fora da rede", 13f), ui.lp(top = 4))
        fun item(icon: Icon?, label: String, color: Int = ui.p.text, run: () -> Unit) = box.addView(
            ui.menuRow(icon, label, color) { close(); run() },
            ui.lp(top = 4),
        )
        // Offline: cinza e sem ação, como o toque no cartão.
        fun sendItem(icon: Icon, label: String, run: () -> Unit) {
            if (p.online) return item(icon, label, run = run)
            box.addView(ui.menuRow(icon, "$label · Fora da rede", ui.p.muted) { ui.toast("${p.name} está fora da rede") }, ui.lp(top = 4))
        }
        box.addView(ui.gap(8))
        sendItem(Icon.SEND, "Enviar arquivos") { pickFiles(p.id) }
        sendItem(Icon.FOLDER, "Enviar pasta") { pickFolder(p.id) }
        if (showsPcFolders(p)) item(Icon.LAPTOP, "Pastas do PC") { openBrowse(p) }
        item(null, "Renomear") { openRename(p) }
        // Interruptor: ligado grava true, desligado grava false; sem regra própria mostra o valor da regra geral.
        val effective = p.autoAccept ?: (snap?.settings?.autoAccept ?: false)
        box.addView(
            ui.switchRow("Aceitar sem perguntar", "Recebe deste aparelho sem pedir a sua resposta.", effective) { engine.setAutoAccept(p.id, it) },
            ui.lp(top = 4),
        )
        if (p.manual) item(null, "Esquecer o endereço") { engine.forgetRemote(p.id) }
        item(null, "Revogar pareamento", ui.p.bad) {
            confirm(
                "Revogar ${p.name}?",
                "Ele deixa de enviar e receber com este aparelho. Para voltar, é preciso parear de novo nos dois lados.",
                "Revogar", true,
            ) { engine.unpair(p.id) }
        }
        layer = overlay.sheet(ScrollView(this).apply { overScrollMode = View.OVER_SCROLL_NEVER; addView(box) }) { close() }
    }

    /** Navega nas pastas que o PC liberou para este aparelho e baixa arquivos (só leitura). */
    private fun openBrowse(p: PeerRow) {
        var layer: Overlay.Layer? = null
        val close = { layer?.let { overlay.close(it) }; Unit }
        val box = modalBox("Pastas de ${p.name}")
        BrowsePanel(this, ui, engine, p, box, close)
        layer = overlay.modal(box) { close() }
    }

    // ───────────── Modais ─────────────

    private fun modalBox(title: String): LinearLayout = ui.card(20).apply {
        background = ui.shape(ui.p.surface, 20f, ui.p.border)
        addView(ui.text(title, 18f, bold = true).apply { setPadding(0, 0, 0, ui.dp(6)) })
    }

    private fun confirm(title: String, message: String, ok: String, danger: Boolean, onOk: () -> Unit) {
        var layer: Overlay.Layer? = null
        val close = { layer?.let { overlay.close(it) }; Unit }
        val box = modalBox(title)
        box.addView(ui.muted(message, 14f))
        val row = ui.hbox().apply { gravity = Gravity.END }
        row.addView(ui.button("Cancelar", Ui.Kind.GHOST) { close() })
        row.addView(ui.button(ok, if (danger) Ui.Kind.DANGER else Ui.Kind.PRIMARY) { close(); onOk() }, ui.lp(w = -2).apply { marginStart = ui.dp(8) })
        box.addView(row, ui.lp(top = 16))
        layer = overlay.modal(box) { close() }
    }

    /** "Descartar alterações?" para qualquer camada com campos editados. */
    private fun confirmDiscard(
        title: String = "Descartar alterações?",
        message: String = "O que você mudou ainda não foi salvo.",
        keep: String = "Continuar editando",
        onDiscard: () -> Unit,
    ) {
        var layer: Overlay.Layer? = null
        val close = { layer?.let { overlay.close(it) }; Unit }
        val box = modalBox(title)
        box.addView(ui.muted(message, 14f))
        val row = ui.hbox().apply { gravity = Gravity.END }
        row.addView(ui.button(keep, Ui.Kind.GHOST) { close() })
        row.addView(ui.button("Descartar", Ui.Kind.DANGER) { close(); onDiscard() }, ui.lp(w = -2).apply { marginStart = ui.dp(8) })
        box.addView(row, ui.lp(top = 16))
        layer = overlay.modal(box) { close() }
    }

    private fun openRename(p: PeerRow) {
        var layer: Overlay.Layer? = null
        val close = { layer?.let { overlay.close(it) }; Unit }
        val box = modalBox("Renomear aparelho")
        val field = ui.input("Nome", p.name)
        box.addView(field, ui.lp(top = 8))
        val save = ui.button("Salvar", Ui.Kind.PRIMARY) {
            engine.rename(p.id, field.text.toString())
            close()
        }
        fun dirty() = field.text.toString().trim() != p.name
        fun refresh() {
            val on = dirty() && field.text.toString().isNotBlank()
            save.isEnabled = on
            save.alpha = if (on) 1f else 0.5f
        }
        field.addTextChangedListener(watcher { refresh() })
        val row = ui.hbox().apply { gravity = Gravity.END }
        row.addView(ui.button("Cancelar", Ui.Kind.GHOST) { if (dirty()) confirmDiscard { close() } else close() })
        row.addView(save, ui.lp(w = -2).apply { marginStart = ui.dp(8) })
        box.addView(row, ui.lp(top = 16))
        refresh()
        layer = overlay.modal(box) { if (dirty()) confirmDiscard { close() } else close() }
    }

    private fun openAddRemote() {
        var layer: Overlay.Layer? = null
        val close = { layer?.let { overlay.close(it) }; Unit }
        var busy = false
        var done = false
        val box = modalBox("Adicionar por nome ou IP")
        box.addView(ui.muted("Use o IP do Tailscale (100.x.x.x) ou o nome MagicDNS do outro aparelho, com o RenanDrop aberto nele.", 13f))
        val field = ui.input("Ex.: 100.101.102.103 ou meu-pc.tailnet.ts.net")
        box.addView(field, ui.lp(top = 12))
        val result = ui.text("", 13f)
        result.visibility = View.GONE
        box.addView(result, ui.lp(top = 10))
        val go = ui.button("Buscar", Ui.Kind.PRIMARY) {}
        val cancel = ui.button("Cancelar", Ui.Kind.GHOST) {}
        fun dirty() = !done && field.text.toString().isNotBlank()
        fun refresh() {
            val on = !busy && (done || field.text.toString().isNotBlank())
            go.isEnabled = on
            go.alpha = if (on) 1f else 0.5f
            go.text = when {
                busy -> "Buscando…"
                done -> "Fechar"
                else -> "Buscar"
            }
            cancel.visibility = if (done) View.GONE else View.VISIBLE
            cancel.isEnabled = !busy
        }
        fun requestClose() {
            if (busy) return
            if (dirty()) confirmDiscard { close() } else close()
        }
        go.setOnClickListener {
            if (done) return@setOnClickListener close()
            busy = true
            result.visibility = View.GONE
            refresh()
            engine.addRemote(field.text.toString()) { r ->
                busy = false
                result.visibility = View.VISIBLE
                when (r) {
                    is RemoteResult.Found -> {
                        done = true
                        result.setTextColor(ui.p.ok)
                        result.text = "Encontrado: ${r.name} · ${routeLabel(r.route)}. " +
                            if (r.paired) "Ele já está pareado e agora também é alcançado por este endereço." else "Ele aparece na grade de aparelhos: toque nele para parear."
                    }
                    is RemoteResult.Failed -> {
                        result.setTextColor(ui.p.bad)
                        result.text = r.message
                    }
                }
                refresh()
            }
        }
        cancel.setOnClickListener { requestClose() }
        field.addTextChangedListener(watcher { refresh() })
        val row = ui.hbox().apply { gravity = Gravity.END }
        row.addView(cancel)
        row.addView(go, ui.lp(w = -2).apply { marginStart = ui.dp(8) })
        box.addView(row, ui.lp(top = 16))
        refresh()
        layer = overlay.modal(box) { requestClose() }
    }

    // ───────────── Pareamento e ofertas ─────────────

    private fun syncAsk(s: Snapshot) {
        val p = s.pair?.takeIf { it.reqId !in dismissed }
        if (pairLayer != null && pairKey != p?.reqId) {
            overlay.close(pairLayer!!)
            pairLayer = null
            pairKey = null
        }
        if (p != null && pairLayer == null && !isFinishing) showPair(p)

        val o = s.offers.firstOrNull { it.tid !in dismissed }
        if (offerLayer != null && offerKey != o?.tid) {
            overlay.close(offerLayer!!)
            offerLayer = null
            offerKey = null
        }
        if (o != null && offerLayer == null && !isFinishing) showOffer(o)
        val waiting = (s.pair != null && pairLayer == null) || (s.offers.isNotEmpty() && offerLayer == null)
        ui.visible(pendingCard, waiting)
    }

    private fun showPair(p: PairPromptView) {
        val box = modalBox(if (p.outgoing) "Pareando com ${p.peerName}" else "${p.peerName} quer parear")
        box.addView(ui.muted("Confira se o mesmo código aparece no outro aparelho.", 14f))
        box.addView(
            ui.text(Format.code(p.code), 40f, ui.p.accent, true).apply { gravity = Gravity.CENTER; letterSpacing = 0.1f },
            ui.lp(top = 16),
        )
        val col = ui.vbox()
        col.addView(ui.button("É o mesmo código", Ui.Kind.PRIMARY) { engine.confirmPair(p.reqId, true) })
        col.addView(ui.button("Não é o mesmo", Ui.Kind.DANGER) { engine.confirmPair(p.reqId, false) }, ui.lp(top = 8))
        box.addView(col, ui.lp(top = 16))
        pairKey = p.reqId
        pairLayer = overlay.modal(box) {
            dismissed.add(p.reqId)
            snap?.let { syncAsk(it) }
        }
    }

    private fun showOffer(o: OfferView) {
        val box = modalBox("${o.peerName} quer enviar")
        box.addView(ui.text(o.summary, 15f, bold = true))
        box.addView(ui.muted("${Format.files(o.files)} · ${Format.bytes(o.total)}", 13f), ui.lp(top = 4))
        val row = ui.hbox().apply { gravity = Gravity.END }
        row.addView(ui.button("Recusar", Ui.Kind.DANGER) { engine.respondOffer(o.tid, false) })
        row.addView(ui.button("Aceitar", Ui.Kind.PRIMARY) { engine.respondOffer(o.tid, true) }, ui.lp(w = -2).apply { marginStart = ui.dp(8) })
        box.addView(row, ui.lp(top = 16))
        offerKey = o.tid
        offerLayer = overlay.modal(box) {
            dismissed.add(o.tid)
            snap?.let { syncAsk(it) }
        }
    }

    // ───────────── Ajustes ─────────────

    private fun openSettings() {
        if (settingsLayer != null) return
        val saved = engine.snapshot.settings
        var draft = saved
        var saving = false
        val panel = ui.vbox().apply { setBackgroundColor(ui.p.surface) }
        val scroll = ScrollView(this).apply { isFillViewport = false; overScrollMode = View.OVER_SCROLL_NEVER }
        val col = ui.vbox().apply { setPadding(ui.dp(20), ui.dp(16), ui.dp(20), ui.dp(16)) }
        scroll.addView(col)
        panel.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))

        val save = ui.button("Salvar", Ui.Kind.PRIMARY) {}
        val cancel = ui.button("Cancelar", Ui.Kind.GHOST) {}
        fun dirty() = draft != saved
        fun refresh() {
            val on = dirty() && !saving && draft.deviceName.isNotBlank()
            save.isEnabled = on
            save.alpha = if (on) 1f else 0.5f
            save.text = if (saving) "Salvando…" else "Salvar"
            cancel.isEnabled = !saving
        }
        fun closeIt() {
            settingsLayer?.let { overlay.close(it) }
            settingsLayer = null
            onFolderPicked = null
        }
        fun requestClose() {
            if (saving) return
            if (dirty()) confirmDiscard { closeIt() } else closeIt()
        }
        fun change(d: AppSettings) {
            draft = d
            refresh()
        }

        val titleRow = ui.hbox()
        titleRow.addView(ui.text("Ajustes", 22f, bold = true), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        titleRow.addView(ui.iconButton(Icon.CLOSE, "Fechar ajustes", ui.p.muted) { requestClose() }.apply { translationX = ui.dpf(12f) })
        col.addView(titleRow)

        col.addView(label("Nome deste aparelho"), ui.lp(top = 20))
        val name = ui.input("Nome", saved.deviceName)
        name.addTextChangedListener(watcher { change(draft.copy(deviceName = name.text.toString().trim())) })
        col.addView(name, ui.lp(top = 6))

        col.addView(label("Onde salvar o que chega"), ui.lp(top = 20))
        val folder = ui.text(folderLabel(recvTarget(saved.recvTree, true), saved.recvTreeName), 15f)
        col.addView(folder, ui.lp(top = 6))
        val folderRow = ui.hbox()
        val useDownloads = ui.button("Usar Downloads", Ui.Kind.GHOST) {}
        fun showFolder() {
            ui.setIfChanged(folder, folderLabel(recvTarget(draft.recvTree, true), draft.recvTreeName))
            useDownloads.visibility = if (draft.recvTree != null) View.VISIBLE else View.GONE
        }
        useDownloads.setOnClickListener {
            change(draft.copy(recvTree = null, recvTreeName = null))
            showFolder()
        }
        folderRow.addView(ui.button("Escolher pasta", Ui.Kind.SECONDARY) {
            onFolderPicked = { uri, n ->
                change(draft.copy(recvTree = uri, recvTreeName = n))
                showFolder()
            }
            try {
                startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), REQ_TREE_SETTINGS)
            } catch (_: Exception) {
                ui.toast("Não foi possível abrir o seletor de pastas")
            }
        })
        folderRow.addView(useDownloads, ui.lp(w = -2).apply { marginStart = ui.dp(8) })
        col.addView(folderRow, ui.lp(top = 8))
        showFolder()

        col.addView(label("Tema"), ui.lp(top = 20))
        val themeRow = ui.hbox()
        val themeButtons = ThemeMode.entries.map { m ->
            ui.button(m.label, Ui.Kind.SECONDARY) {}.apply {
                setPadding(ui.dp(4), 0, ui.dp(4), 0)
                maxLines = 1
                setAutoSizeTextTypeUniformWithConfiguration(11, 14, 1, android.util.TypedValue.COMPLEX_UNIT_SP)
            }.also { b -> themeRow.addView(b, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { if (m != ThemeMode.AUTO) marginStart = ui.dp(6) }) }
        }
        fun styleThemes() {
            ThemeMode.entries.forEachIndexed { i, m ->
                val sel = draft.theme == m
                themeButtons[i].background = ui.shape(if (sel) ui.p.accent else ui.p.surface2, 12f, if (sel) ui.p.accent else ui.p.border)
                themeButtons[i].setTextColor(if (sel) ui.p.onAccent else ui.p.text)
            }
        }
        ThemeMode.entries.forEachIndexed { i, m ->
            themeButtons[i].setOnClickListener {
                change(draft.copy(theme = m))
                styleThemes()
            }
        }
        styleThemes()
        col.addView(themeRow, ui.lp(top = 6))

        col.addView(ui.switchRow("Receber sem perguntar", "De aparelhos pareados. Cada aparelho pode ter a sua regra.", saved.autoAccept) { change(draft.copy(autoAccept = it)) }, ui.lp(top = 16))
        col.addView(ui.switchRow("Iniciar com o aparelho", "Deixa o RenanDrop pronto para receber depois de reiniciar.", saved.boot) { change(draft.copy(boot = it)) }, ui.lp(top = 4))
        col.addView(ui.switchRow("Usar Tailscale", tailscaleText(engine.snapshot.tailscale), saved.tailscale) { change(draft.copy(tailscale = it)) }, ui.lp(top = 4))

        col.addView(label("Conexões paralelas"), ui.lp(top = 20))
        val lanesRow = ui.hbox()
        val lanes = ui.text(saved.lanes.toString(), 18f, bold = true).apply { gravity = Gravity.CENTER; minWidth = ui.dp(40) }
        fun step(d: Int) {
            val n = (draft.lanes + d).coerceIn(1, 8)
            lanes.text = n.toString()
            change(draft.copy(lanes = n))
        }
        lanesRow.addView(ui.button("−", Ui.Kind.SECONDARY) { step(-1) })
        lanesRow.addView(lanes)
        lanesRow.addView(ui.button("+", Ui.Kind.SECONDARY) { step(1) })
        col.addView(lanesRow, ui.lp(top = 6))
        col.addView(ui.muted("Mais conexões aproveitam melhor redes rápidas. 4 funciona bem na maioria.", 12f), ui.lp(top = 6))

        val pm = getSystemService(PowerManager::class.java)
        if (!pm.isIgnoringBatteryOptimizations(packageName)) {
            col.addView(label("Bateria"), ui.lp(top = 20))
            col.addView(ui.muted("Sem restrição, o Android não suspende o RenanDrop em segundo plano.", 12f), ui.lp(top = 4))
            col.addView(
                ui.button("Permitir sem restrição", Ui.Kind.SECONDARY) {
                    try {
                        startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$packageName")))
                    } catch (_: Exception) {
                        try {
                            startActivity(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
                        } catch (_: Exception) {
                            ui.toast("Não foi possível abrir as configurações de bateria")
                        }
                    }
                },
                ui.lp(top = 8),
            )
        }

        val footer = ui.hbox().apply {
            gravity = Gravity.END or Gravity.CENTER_VERTICAL
            setPadding(ui.dp(20), ui.dp(12), ui.dp(20), ui.dp(12))
            background = ui.shape(ui.p.surface, 0f)
        }
        cancel.setOnClickListener { requestClose() }
        footer.addView(cancel)
        footer.addView(save, ui.lp(w = -2).apply { marginStart = ui.dp(8) })
        panel.addView(footer)

        fun doSave() {
            saving = true
            refresh()
            engine.applySettings(draft) {
                saving = false
                closeIt()
                ui.toast("Ajustes salvos")
            }
        }
        save.setOnClickListener {
            val active = engine.snapshot.active
            if (saved.needsNodeRestart(draft) && active > 0) {
                confirm(
                    "Reiniciar o serviço?",
                    "Há $active transferência(s) em andamento. Elas serão interrompidas; os envios podem ser retomados depois.",
                    "Salvar e reiniciar", false,
                ) { doSave() }
            } else doSave()
        }
        refresh()
        settingsLayer = overlay.drawer(panel) { requestClose() }
    }

    private fun label(s: String): TextView = ui.text(s, 13f, ui.p.muted, true)

    companion object {
        /** Fica fora da instância: a troca de tema recria a tela e não pode perder o aviso de "Entregue". */
        private val deliveries = DeliveryWatch()
        const val EXTRA_TAB = "tab"
        const val EXTRA_SEND = "send"
        private const val REQ_FILES = 11
        private const val REQ_TREE_SEND = 12
        private const val REQ_TREE_SETTINGS = 13
    }
}

/** Radar do estado vazio: ícone de celular no meio e dois anéis sutis. */
private class RadarView(ctx: android.content.Context, ui: Ui) : FrameLayout(ctx) {
    private val ring = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
        style = android.graphics.Paint.Style.STROKE
        strokeWidth = ui.dpf(1.5f)
        color = ui.p.accent
    }

    init {
        setWillNotDraw(false)
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        addView(ui.iconCircle(Icon.PHONE, 64), LayoutParams(ui.dp(64), ui.dp(64), Gravity.CENTER))
    }

    override fun onDraw(c: android.graphics.Canvas) {
        val cx = width / 2f
        val cy = height / 2f
        ring.alpha = 56
        c.drawCircle(cx, cy, width * 0.30f, ring)
        ring.alpha = 28
        c.drawCircle(cx, cy, width * 0.45f, ring)
    }
}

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
import dev.renandrop.protocol.clip.Settings as ClipSettings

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

    // lista única: copiados e arquivos
    private lateinit var clipPanel: ClipPanel

    // ajustes
    private var settingsLayer: Overlay.Layer? = null
    private var settingsScroll: ScrollView? = null
    private var settingsRefresh: (() -> Unit)? = null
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
        // Trocar o tema recria a tela: os Ajustes voltam abertos, no mesmo ponto da rolagem.
        if (savedInstanceState?.getBoolean(STATE_SETTINGS) == true) {
            openSettings()
            val y = savedInstanceState.getInt(STATE_SETTINGS_Y)
            settingsScroll?.let { sc -> sc.post { sc.scrollTo(0, y) } }
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putBoolean(STATE_SETTINGS, settingsLayer != null)
        outState.putInt(STATE_SETTINGS_Y, settingsScroll?.scrollY ?: 0)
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
        if (BuildConfig.DEBUG && i.getBooleanExtra(EXTRA_SEED, false)) {
            // Provas de tela no emulador do CI: o histórico de lá nasce vazio.
            i.removeExtra(EXTRA_SEED)
            engine.seedHistory(sampleHistory(System.currentTimeMillis(), samplePhoto()))
        }
        // Só existe no build de depuração (no release o objeto não faz nada): semeia os copiados de mentira das provas de tela.
        i.getStringExtra(EXTRA_SEED_CLIP)?.let {
            i.removeExtra(EXTRA_SEED_CLIP)
            DebugSeed.seed(engine, it)
        }
        if (BuildConfig.DEBUG && i.getBooleanExtra(EXTRA_SEED_PAIR, false)) {
            // Prova de tela do pareamento: abre o pedido com um aparelho e um código de mentira.
            i.removeExtra(EXTRA_SEED_PAIR)
            root.post { showPair(PairPromptView(SEED_PAIR_ID, "Notebook da Maria", "482913", false)) }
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

        // Lista única: copiados e arquivos (enviados e recebidos) juntos, pela hora
        clipPanel = ClipPanel(ui, engine, this) { onOk ->
            confirm(
                "Limpar o histórico?",
                "Apaga os itens copiados e as transferências concluídas. Os itens fixados ficam, e os arquivos já recebidos continuam na pasta de recebimento.",
                "Limpar", true,
            ) { onOk() }
        }
        content.addView(clipPanel.view)

        // Botão flutuante "Enviar arquivos": inteiro no topo; ao rolar, fica só o ícone para não cobrir os cartões.
        val fabLabel = ui.text("Enviar", 15f, p.onAccent, true)
        fab = ui.hbox().apply {
            gravity = Gravity.CENTER
            minimumHeight = ui.dp(56)
            minimumWidth = ui.dp(56)
            setPadding(ui.dp(20), 0, ui.dp(22), 0)
            background = ui.ripple(ui.shape(p.accent, 28f))
            elevation = ui.dpf(6f)
            isClickable = true
            isFocusable = true
            contentDescription = "Enviar"
            addView(ui.icon(Icon.SEND, p.onAccent, 22))
            addView(fabLabel, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginStart = ui.dp(10) })
            setOnClickListener { chooseWhatToSend() }
        }
        scroll.setOnScrollChangeListener { _, _, y, _, _ ->
            val full = y < ui.dp(24)
            if (full != (fabLabel.visibility == View.VISIBLE)) {
                ui.visible(fabLabel, full)
                fab.setPadding(ui.dp(if (full) 20 else 17), 0, ui.dp(if (full) 22 else 17), 0)
            }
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
        clipPanel.render(s)
        if (sheetLayer != null) sendPanel.render(s)
        settingsRefresh?.invoke()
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
        val clipOpen = s.clip.status.state == "active" || s.clip.status.state == "paused"
        val clipDevices = s.clip.devices.associateBy { it.id }
        val moving = HashMap<String, TransferInfo>()
        for (t in s.transfers) if (t.state == TransferState.SENDING || t.state == TransferState.RECEIVING) moving.putIfAbsent(t.peerId, t)
        for (id in cards.keys.filter { k -> peers.none { it.id == k } }) cards.remove(id)
        val views = ArrayList<View>()
        for (p in peers) {
            val card = cards.getOrPut(p.id) { DeviceCardView(ui, this) }
            card.bind(p, moving[p.id])
            card.bindClip(if (clipOpen) clipDevices[p.id] else null)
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

    /** O envio falhou e o app foi fechado: os arquivos não ficaram guardados, então abre a escolha já com o mesmo aparelho. */
    override fun sendAgain(e: HistoryEntry) {
        val p = snap?.peers?.firstOrNull { it.paired && it.name == e.peer }
        when {
            p == null -> ui.toast("${e.peer} não está mais pareado")
            !p.online -> ui.toast("${e.peer} está fora da rede")
            else -> sendTo(p)
        }
    }

    override fun open(e: HistoryEntry) {
        if (!Opener.launch(this, Opener.open(e.saved))) ui.toast("Nenhum app consegue abrir este arquivo")
    }

    override fun showFolder(e: HistoryEntry) {
        if (!Opener.launch(this, Opener.folder(e.saved), Opener.downloads())) ui.toast("Não foi possível abrir a pasta")
    }

    override fun clipDevice(p: PeerRow, on: Boolean) {
        engine.clipSetDevice(p.id, on) { err -> if (err != null) ui.toast(err) }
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

    private fun confirm(title: String, message: String, ok: String, danger: Boolean, onCancel: () -> Unit = {}, onOk: () -> Unit) {
        var layer: Overlay.Layer? = null
        val close = { layer?.let { overlay.close(it) }; Unit }
        val box = modalBox(title)
        box.addView(ui.muted(message, 14f))
        val row = ui.hbox().apply { gravity = Gravity.END }
        row.addView(ui.button("Cancelar", Ui.Kind.GHOST) { close(); onCancel() })
        row.addView(ui.button(ok, if (danger) Ui.Kind.DANGER else Ui.Kind.PRIMARY) { close(); onOk() }, ui.lp(w = -2).apply { marginStart = ui.dp(8) })
        box.addView(row, ui.lp(top = 16))
        layer = overlay.modal(box) { close(); onCancel() }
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

    private fun openRename(p: PeerRow) = editText("Renomear aparelho", "Nome", p.name) { engine.rename(p.id, it) }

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
        if (pairLayer != null && pairKey != p?.reqId && pairKey != SEED_PAIR_ID) {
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
        var clipOn = true
        box.addView(
            ui.switchRow(
                "Ligar a área de transferência",
                "Textos, imagens e arquivos copiados passam a ser trocados com este aparelho, nos dois lados. Dá para desligar depois no cartão dele.",
                true,
            ) { clipOn = it },
            ui.lp(top = 16),
        )
        val col = ui.vbox()
        col.addView(ui.button("É o mesmo código", Ui.Kind.PRIMARY) { engine.confirmPair(p.reqId, true, clipOn) })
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

    /**
     * Ajustes em tela cheia: cada mudança vale na hora, sem Salvar. O que reinicia o serviço (nome, receber sem perguntar,
     * conexões) pede confirmação quando há transferência em andamento; recusado, o controle volta ao valor de antes.
     */
    private fun openSettings() {
        if (settingsLayer != null) return
        var current = engine.snapshot.settings
        val updaters = ArrayList<() -> Unit>()
        // Com o "Reiniciar o serviço?" aberto, o controle fica como a pessoa deixou até ela responder.
        var asking = false
        fun refresh() {
            if (!asking) updaters.forEach { it() }
        }
        fun closeIt() {
            settingsLayer?.let { overlay.close(it) }
            settingsLayer = null
            settingsScroll = null
            settingsRefresh = null
            onFolderPicked = null
        }
        fun change(next: AppSettings) {
            if (next == current) return
            fun go() {
                current = next
                engine.applySettings(next) {}
                refresh()
            }
            val active = engine.snapshot.active
            if (current.needsNodeRestart(next) && active > 0) {
                asking = true
                confirm(
                    "Reiniciar o serviço?",
                    "Há $active transferência(s) em andamento. Elas serão interrompidas; os envios podem ser retomados depois.",
                    "Reiniciar", true, onCancel = { asking = false; refresh() },
                ) { asking = false; go() }
            } else go()
        }

        val page = ui.vbox()
        val bar = ui.hbox().apply { setPadding(ui.dp(4), ui.dp(4), ui.dp(16), ui.dp(4)) }
        bar.addView(ui.iconButton(Icon.BACK, "Voltar") { closeIt() })
        bar.addView(ui.text("Ajustes", 20f, bold = true), ui.lp(w = -2).apply { marginStart = ui.dp(4) })
        page.addView(bar)
        val scroll = ScrollView(this).apply { overScrollMode = View.OVER_SCROLL_NEVER }
        val col = ui.vbox().apply { setPadding(ui.dp(16), 0, ui.dp(16), ui.dp(24)) }
        scroll.addView(col)
        page.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))

        fun group(title: String): LinearLayout {
            col.addView(ui.text(title.uppercase(), 12f, ui.p.accent, true).apply {
                letterSpacing = 0.06f
                setPadding(ui.dp(4), ui.dp(20), 0, ui.dp(8))
            })
            return ui.card(0).also { col.addView(it) }
        }
        /** Linha de um grupo: título, ajuda embaixo e o controle à direita. Devolve o texto de ajuda, para atualizar. */
        fun row(box: LinearLayout, title: String, hint: String, end: View?, onClick: (() -> Unit)?): TextView {
            if (box.childCount > 0) {
                box.addView(
                    View(this).apply { setBackgroundColor(ui.p.border) },
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, maxOf(1, ui.dp(1))).apply { marginStart = ui.dp(16) },
                )
            }
            val sub = ui.muted(hint, 13f).apply { setPadding(0, ui.dp(3), 0, 0) }
            val line = ui.hbox().apply {
                minimumHeight = ui.dp(56)
                setPadding(ui.dp(16), ui.dp(10), ui.dp(if (onClick != null && end == null) 12 else 8), ui.dp(10))
                val texts = ui.vbox().apply {
                    addView(ui.text(title, 15f))
                    addView(sub)
                }
                addView(texts, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ui.dp(12) })
                if (end != null) addView(end) else if (onClick != null) addView(ui.icon(Icon.CHEVRON, ui.p.muted, 18))
                if (onClick != null) {
                    isClickable = true
                    isFocusable = true
                    background = ui.ripple(ui.shape(android.graphics.Color.TRANSPARENT, 14f))
                    setOnClickListener { onClick() }
                }
            }
            box.addView(line)
            return sub
        }
        fun toggle(box: LinearLayout, title: String, hint: String, get: (AppSettings) -> Boolean, set: (AppSettings, Boolean) -> AppSettings): TextView {
            var silent = false
            val sw = ui.switch(title, get(current)) { if (!silent) change(set(current, it)) }
            updaters.add {
                silent = true
                sw.isChecked = get(current)
                silent = false
            }
            return row(box, title, hint, sw) { sw.toggle() }
        }

        // Este aparelho
        val device = group("Este aparelho")
        val nameSub = row(device, "Nome", current.deviceName, null) {
            editText("Nome deste aparelho", "Nome", current.deviceName) { change(current.copy(deviceName = it)) }
        }
        updaters.add { ui.setIfChanged(nameSub, current.deviceName) }
        fun pickRecvFolder() {
            onFolderPicked = { uri, n -> change(current.copy(recvTree = uri, recvTreeName = n)) }
            try {
                startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), REQ_TREE_SETTINGS)
            } catch (_: Exception) {
                ui.toast("Não foi possível abrir o seletor de pastas")
            }
        }
        fun folderText() = folderLabel(recvTarget(current.recvTree, true), current.recvTreeName)
        val folderSub = row(device, "Pasta de recebimento", folderText(), null) {
            if (current.recvTree == null) pickRecvFolder()
            else {
                var layer: Overlay.Layer? = null
                val close = { layer?.let { overlay.close(it) }; Unit }
                val box = modalBox("Pasta de recebimento")
                box.addView(ui.menuRow(Icon.FOLDER, "Escolher outra pasta") { close(); pickRecvFolder() })
                box.addView(ui.menuRow(Icon.DOWN, "Usar Downloads/RenanDrop") { close(); change(current.copy(recvTree = null, recvTreeName = null)) })
                layer = overlay.modal(box) { close() }
            }
        }
        updaters.add { ui.setIfChanged(folderSub, folderText()) }

        // Recebimento
        val recv = group("Recebimento")
        toggle(recv, "Receber sem perguntar", "De aparelhos pareados. Cada aparelho pode ter a sua regra.", { it.autoAccept }) { s, v -> s.copy(autoAccept = v) }
        toggle(recv, "Iniciar com o aparelho", "Deixa o RenanDrop pronto para receber depois de reiniciar.", { it.boot }) { s, v -> s.copy(boot = v) }

        // Área de transferência: só com o canal aberto (ou pausado); sem ele, uma linha explica.
        col.addView(
            ui.text("ÁREA DE TRANSFERÊNCIA", 12f, ui.p.accent, true).apply {
                letterSpacing = 0.06f
                setPadding(ui.dp(4), ui.dp(20), 0, ui.dp(8))
            },
        )
        val clipBox = ui.card(0).also { col.addView(it) }
        val clipOff = ui.muted(
            "Indisponível enquanto a área de transferência está desligada, em espera ou com erro. O envio de arquivos segue normal.",
            13f,
        ).apply { setPadding(ui.dp(4), 0, ui.dp(4), 0) }
        col.addView(clipOff)
        fun cs(): ClipSettings = engine.snapshot.clip.settings
        fun clipSwitch(title: String, hint: String, get: (ClipSettings) -> Boolean, set: (ClipSettings, Boolean) -> ClipSettings) {
            var silent = false
            val sw = ui.switch(title, get(cs())) { v ->
                if (!silent && v != get(cs())) engine.clipUpdateSettings({ set(it, v) }) { err -> err?.let { ui.toast(it) }; refresh() }
            }
            updaters.add {
                silent = true
                sw.isChecked = get(cs())
                silent = false
            }
            row(clipBox, title, hint, sw) { sw.toggle() }
        }
        fun clipNumber(title: String, hint: (ClipSettings) -> String, get: (ClipSettings) -> Long, range: LongRange, set: (ClipSettings, Long) -> ClipSettings) {
            val sub = row(clipBox, title, hint(cs()), null) {
                editText(title, title, get(cs()).toString(), numeric = true) { t ->
                    val n = t.toLongOrNull()?.coerceIn(range.first, range.last) ?: return@editText
                    engine.clipUpdateSettings({ set(it, n) }) { err -> err?.let { ui.toast(it) }; refresh() }
                }
            }
            updaters.add { ui.setIfChanged(sub, hint(cs())) }
        }
        clipSwitch("Pausar a área de transferência", "Nada é copiado, enviado nem recebido enquanto estiver pausada.", { it.paused }) { s, v -> s.copy(paused = v) }
        clipSwitch("Compartilhar imagens", "Imagens copiadas vão para os aparelhos ligados.", { it.syncImages }) { s, v -> s.copy(syncImages = v) }
        clipSwitch("Compartilhar arquivos", "Arquivos copiados vão para os aparelhos ligados.", { it.syncFiles }) { s, v -> s.copy(syncFiles = v) }
        clipNumber("Guardar o histórico por", { "${it.retentionDays} dias. Os fixados não expiram." }, { it.retentionDays }, 1L..3650L) { s, n -> s.copy(retentionDays = n) }
        clipNumber("Maior item compartilhado", { "${it.maxBlobMb} MB, para imagem ou arquivo." }, { it.maxBlobMb }, 1L..100L) { s, n -> s.copy(maxBlobMb = n) }
        fun clipOpen(): Boolean = engine.snapshot.clip.let { it.status.state == "active" || it.status.state == "paused" || it.paused }
        updaters.add {
            val open = clipOpen()
            ui.visible(clipBox, open)
            ui.visible(clipOff, !open)
        }
        ui.visible(clipBox, clipOpen())
        ui.visible(clipOff, !clipOpen())

        // Rede
        val net = group("Rede")
        val tsSub = toggle(net, "Usar Tailscale", tailscaleText(engine.snapshot.tailscale), { it.tailscale }) { s, v -> s.copy(tailscale = v) }
        updaters.add { ui.setIfChanged(tsSub, tailscaleText(engine.snapshot.tailscale)) }
        val lanes = ui.text(current.lanes.toString(), 16f, bold = true).apply { gravity = Gravity.CENTER; minWidth = ui.dp(32) }
        val stepper = ui.hbox().apply {
            fun step(sign: String, desc: String, d: Int) = addView(
                ui.button(sign, Ui.Kind.SECONDARY) { change(current.copy(lanes = (current.lanes + d).coerceIn(1, 8))) }.apply {
                    contentDescription = desc
                    setPadding(0, 0, 0, 0)
                },
                LinearLayout.LayoutParams(ui.dp(48), ui.dp(48)),
            )
            step("−", "Menos conexões", -1)
            addView(lanes)
            step("+", "Mais conexões", 1)
        }
        row(net, "Conexões paralelas", "Mais conexões aproveitam redes rápidas. 4 funciona bem na maioria.", stepper, null)
        updaters.add { ui.setIfChanged(lanes, current.lanes.toString()) }

        // Aparência
        val look = group("Aparência")
        look.setPadding(ui.dp(16), ui.dp(12), ui.dp(16), ui.dp(14))
        look.addView(ui.text("Tema", 15f))
        val themeRow = ui.hbox()
        val themeButtons = ThemeMode.entries.map { m ->
            ui.button(m.label, Ui.Kind.SECONDARY) { change(current.copy(theme = m)) }.apply {
                setPadding(ui.dp(4), 0, ui.dp(4), 0)
                maxLines = 1
                setAutoSizeTextTypeUniformWithConfiguration(11, 14, 1, android.util.TypedValue.COMPLEX_UNIT_SP)
            }.also { b -> themeRow.addView(b, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { if (m != ThemeMode.AUTO) marginStart = ui.dp(6) }) }
        }
        var styled: ThemeMode? = null
        // Roda a cada snapshot: só refaz os fundos quando o tema escolhido muda (trocar o fundo corta o efeito de toque).
        fun styleThemes() {
            if (styled == current.theme) return
            styled = current.theme
            ThemeMode.entries.forEachIndexed { i, m -> styleTheme(themeButtons[i], current.theme == m) }
        }
        styleThemes()
        updaters.add { styleThemes() }
        look.addView(themeRow, ui.lp(top = 10))

        // Bateria: só enquanto o sistema restringe o app em segundo plano
        if (!getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(packageName)) {
            row(group("Bateria"), "Permitir sem restrição", "Assim o Android não suspende o RenanDrop em segundo plano.", null) {
                try {
                    startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$packageName")))
                } catch (_: Exception) {
                    try {
                        startActivity(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
                    } catch (_: Exception) {
                        ui.toast("Não foi possível abrir as configurações de bateria")
                    }
                }
            }
        }

        // Atualização: o app já procura ao abrir; aqui a pessoa pede na hora e vê a resposta.
        fun updateText(found: Boolean?) = when (found) {
            true -> (Updater.state as? Updater.State.Available)?.let { "Versão ${it.version} disponível. Toque para atualizar." } ?: "Atualização em andamento."
            false -> "Você já tem a versão mais recente."
            null -> "Não foi possível verificar. Confira a internet e tente de novo."
        }
        val idle = Updater.state is Updater.State.Idle
        lateinit var updateSub: TextView
        updateSub = row(group("Sobre"), "Verificar atualizações", if (idle) "Versão instalada: ${BuildConfig.VERSION_NAME}" else updateText(true), null) {
            if (Updater.state is Updater.State.Available) {
                closeIt()
                startUpdate()
            } else {
                ui.setIfChanged(updateSub, "Procurando…")
                Updater.check(force = true) { ui.setIfChanged(updateSub, updateText(it)) }
            }
        }

        // A versão da tela principal fica coberta por esta página.
        col.addView(
            ui.muted(Format.buildLabel(BuildConfig.VERSION_NAME, BuildConfig.BUILT_AT), 11f).apply { gravity = Gravity.CENTER; alpha = 0.8f },
            ui.lp(top = 24),
        )

        settingsScroll = scroll
        settingsRefresh = { refresh() }
        settingsLayer = overlay.page(page) { closeIt() }
    }

    /** Diálogo de um campo de texto: Cancelar e OK; com texto mudado, fechar pergunta se descarta. */
    private fun editText(title: String, hint: String, value: String, numeric: Boolean = false, onOk: (String) -> Unit) {
        var layer: Overlay.Layer? = null
        val close = { layer?.let { overlay.close(it) }; Unit }
        val box = modalBox(title)
        val field = ui.input(hint, value)
        if (numeric) field.inputType = android.text.InputType.TYPE_CLASS_NUMBER
        box.addView(field, ui.lp(top = 8))
        fun text() = field.text.toString().trim()
        fun dirty() = text() != value
        val ok = ui.button("OK", Ui.Kind.PRIMARY) {
            close()
            onOk(text())
        }
        fun refresh() {
            val on = dirty() && text().isNotEmpty()
            ok.isEnabled = on
            ok.alpha = if (on) 1f else 0.5f
        }
        field.addTextChangedListener(watcher { refresh() })
        fun requestClose() = if (dirty()) confirmDiscard { close() } else close()
        val row = ui.hbox().apply { gravity = Gravity.END }
        row.addView(ui.button("Cancelar", Ui.Kind.GHOST) { requestClose() })
        row.addView(ok, ui.lp(w = -2).apply { marginStart = ui.dp(8) })
        box.addView(row, ui.lp(top = 16))
        refresh()
        layer = overlay.modal(box) { requestClose() }
    }


    private fun styleTheme(b: TextView, sel: Boolean) {
        b.background = ui.ripple(ui.shape(if (sel) ui.p.accent else ui.p.surface2, 12f, if (sel) ui.p.accent else ui.p.border))
        b.setTextColor(if (sel) ui.p.onAccent else ui.p.text)
        b.isSelected = sel
    }

    /** Foto de exemplo na galeria (só nas provas de tela, em build de depuração): dá à miniatura algo real para carregar. */
    private fun samplePhoto(): String? = runCatching {
        val bmp = android.graphics.Bitmap.createBitmap(480, 480, android.graphics.Bitmap.Config.ARGB_8888)
        val c = android.graphics.Canvas(bmp)
        val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
        paint.shader = android.graphics.LinearGradient(0f, 0f, 0f, 480f, 0xFF3B82F6.toInt(), 0xFFFDBA74.toInt(), android.graphics.Shader.TileMode.CLAMP)
        c.drawRect(0f, 0f, 480f, 300f, paint)
        paint.shader = null
        paint.color = 0xFFFDE68A.toInt()
        c.drawCircle(340f, 190f, 60f, paint)
        paint.color = 0xFF0EA5E9.toInt()
        c.drawRect(0f, 300f, 480f, 380f, paint)
        paint.color = 0xFFF5DEB3.toInt()
        c.drawRect(0f, 380f, 480f, 480f, paint)
        val values = android.content.ContentValues().apply {
            put(android.provider.MediaStore.MediaColumns.DISPLAY_NAME, "Foto da praia.jpg")
            put(android.provider.MediaStore.MediaColumns.MIME_TYPE, "image/jpeg")
            put(android.provider.MediaStore.MediaColumns.RELATIVE_PATH, "Pictures/RenanDrop")
        }
        val uri = contentResolver.insert(android.provider.MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values) ?: error("sem galeria")
        contentResolver.openOutputStream(uri)?.use { bmp.compress(android.graphics.Bitmap.CompressFormat.JPEG, 90, it) }
        uri.toString()
    }.getOrNull()

    companion object {
        /** Fica fora da instância: a troca de tema recria a tela e não pode perder o aviso de "Entregue". */
        private val deliveries = DeliveryWatch()
        const val EXTRA_TAB = "tab"
        const val EXTRA_SEND = "send"

        /** Só em build de depuração: troca o histórico por exemplos (provas de tela do CI). */
        const val EXTRA_SEED = "seed"

        /** Provas de tela da lista única: `full`, `empty`, `paused` ou `resume` (só faz algo no build de depuração, ver `DebugSeed`). */
        const val EXTRA_SEED_CLIP = "seed_clip"

        /** Só no build de depuração: abre o pedido de pareamento de mentira das provas de tela. */
        const val EXTRA_SEED_PAIR = "seed_pair"
        private const val SEED_PAIR_ID = "seed-pair"
        private const val STATE_SETTINGS = "settings"
        private const val STATE_SETTINGS_Y = "settingsY"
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

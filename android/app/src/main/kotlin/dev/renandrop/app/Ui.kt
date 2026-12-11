package dev.renandrop.app

import android.animation.ValueAnimator
import android.content.Context
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.os.Build
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.Window
import android.view.WindowInsets
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.Switch
import android.widget.TextView
import android.widget.Toast

/** Paleta, medidas e peças de interface (Views simples, sem AndroidX). */
class Ui(val ctx: Context, val p: Palette) {
    private val density = ctx.resources.displayMetrics.density
    val thumbs: Thumbs get() = Thumbs.of(ctx, dp(88))

    fun dp(v: Int): Int = (v * density + 0.5f).toInt()
    fun dpf(v: Float): Float = v * density

    fun shape(fill: Int, radiusDp: Float, stroke: Int = 0): GradientDrawable = GradientDrawable().apply {
        setColor(fill)
        cornerRadius = dpf(radiusDp)
        if (stroke != 0) setStroke(maxOf(1, dp(1)), stroke)
    }

    fun ripple(content: android.graphics.drawable.Drawable): android.graphics.drawable.Drawable =
        RippleDrawable(ColorStateList.valueOf(if (p.dark) 0x33FFFFFF else 0x22000000), content, null)

    fun text(s: CharSequence, sp: Float = 14f, color: Int = p.text, bold: Boolean = false): TextView = TextView(ctx).apply {
        text = s
        textSize = sp
        setTextColor(color)
        if (bold) typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
        includeFontPadding = false
        setLineSpacing(dpf(2f), 1f)
    }

    fun muted(s: CharSequence, sp: Float = 13f): TextView = text(s, sp, p.muted)

    fun vbox(): LinearLayout = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }

    fun hbox(): LinearLayout = LinearLayout(ctx).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
    }

    fun lp(w: Int = ViewGroup.LayoutParams.MATCH_PARENT, h: Int = ViewGroup.LayoutParams.WRAP_CONTENT, top: Int = 0, weight: Float = 0f): LinearLayout.LayoutParams =
        LinearLayout.LayoutParams(w, h, weight).apply { topMargin = dp(top) }

    fun gap(h: Int): View = View(ctx).apply { layoutParams = LinearLayout.LayoutParams(1, dp(h)) }

    fun card(padding: Int = 16): LinearLayout = vbox().apply {
        background = shape(p.surface, 14f, p.border)
        setPadding(dp(padding), dp(padding), dp(padding), dp(padding))
    }

    enum class Kind { PRIMARY, SECONDARY, DANGER, GHOST, TEXT }

    fun button(label: String, kind: Kind = Kind.SECONDARY, onClick: () -> Unit): TextView = TextView(ctx).apply {
        text = label
        textSize = 14f
        gravity = Gravity.CENTER
        minHeight = dp(48)
        minimumWidth = dp(48)
        setPadding(dp(16), 0, dp(16), 0)
        typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
        isClickable = true
        isFocusable = true
        val bg: android.graphics.drawable.Drawable = when (kind) {
            Kind.PRIMARY -> shape(p.accent, 12f)
            Kind.SECONDARY -> shape(p.surface2, 12f, p.border)
            Kind.DANGER -> shape(p.surface2, 12f, p.border)
            Kind.GHOST, Kind.TEXT -> shape(Color.TRANSPARENT, 12f)
        }
        background = ripple(bg)
        setTextColor(
            when (kind) {
                Kind.PRIMARY -> p.onAccent
                Kind.DANGER -> p.bad
                Kind.GHOST -> p.muted
                Kind.TEXT -> p.accent
                else -> p.text
            },
        )
        setOnClickListener { onClick() }
    }

    /** Botão em pílula para as ações de um cartão: 36 dp à vista, 48 dp de alvo de toque. */
    fun pill(label: String, primary: Boolean = false, onClick: () -> Unit): FrameLayout = FrameLayout(ctx).apply {
        minimumHeight = dp(48)
        isClickable = true
        isFocusable = true
        contentDescription = label
        addView(
            TextView(ctx).apply {
                text = label
                textSize = 13f
                gravity = Gravity.CENTER
                minWidth = dp(48)
                setPadding(dp(14), 0, dp(14), 0)
                typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
                setTextColor(if (primary) p.onAccent else p.text)
                background = ripple(shape(if (primary) p.accent else p.surface2, 18f, if (primary) 0 else p.border))
                isDuplicateParentStateEnabled = true
            },
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, dp(36), Gravity.CENTER),
        )
        setOnClickListener { onClick() }
    }

    /** Círculo suave com um ícone dentro (aparelho, ação). */
    fun iconCircle(kind: Icon, sizeDp: Int = 48, active: Boolean = true, description: String? = null): FrameLayout = FrameLayout(ctx).apply {
        background = GradientDrawable().apply {
            shape = GradientDrawable.OVAL
            setColor(if (active) p.accentSoft else p.surface2)
        }
        layoutParams = LinearLayout.LayoutParams(dp(sizeDp), dp(sizeDp))
        addView(icon(kind, if (active) p.accent else p.muted, sizeDp / 2, description), FrameLayout.LayoutParams(dp(sizeDp / 2), dp(sizeDp / 2), Gravity.CENTER))
        if (description == null) importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
    }

    fun icon(kind: Icon, color: Int = p.text, sizeDp: Int = 24, description: String? = null): IconView = IconView(ctx, kind, color, dpf(1.8f)).apply {
        layoutParams = LinearLayout.LayoutParams(dp(sizeDp), dp(sizeDp))
        if (description != null) contentDescription = description else importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    /** Botão só com ícone, alvo de 48 dp. */
    fun iconButton(kind: Icon, description: String, color: Int = p.text, onClick: () -> Unit): FrameLayout = FrameLayout(ctx).apply {
        minimumWidth = dp(48)
        minimumHeight = dp(48)
        isClickable = true
        isFocusable = true
        contentDescription = description
        background = ripple(shape(Color.TRANSPARENT, 24f))
        addView(icon(kind, color, 22), FrameLayout.LayoutParams(dp(22), dp(22), Gravity.CENTER))
        layoutParams = LinearLayout.LayoutParams(dp(48), dp(48))
        setOnClickListener { onClick() }
    }

    /** Folha de baixo: cantos arredondados só em cima. */
    fun sheetShape(): GradientDrawable = GradientDrawable().apply {
        setColor(p.surface)
        val r = dpf(20f)
        cornerRadii = floatArrayOf(r, r, r, r, 0f, 0f, 0f, 0f)
    }

    fun input(hint: String, value: String = "", lines: Int = 1): EditText = EditText(ctx).apply {
        setText(value)
        this.hint = hint
        setHintTextColor(p.muted)
        setTextColor(p.text)
        textSize = 15f
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        isSingleLine = lines == 1
        minHeight = dp(48)
        setPadding(dp(14), dp(10), dp(14), dp(10))
        background = shape(p.surface2, 12f, p.border)
        highlightColor = p.accent
    }

    fun switchRow(label: String, hint: String?, checked: Boolean, onChange: (Boolean) -> Unit): View = hbox().apply {
        minimumHeight = dp(52)
        val col = vbox().apply {
            addView(text(label, 15f))
            if (hint != null) addView(muted(hint, 12f).apply { setPadding(0, dp(2), 0, 0) })
        }
        addView(col, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(12) })
        addView(switch(label, checked, onChange))
    }

    /** Interruptor nas cores do tema. `onChange` também dispara quando o valor é trocado por código. */
    fun switch(label: String, checked: Boolean, onChange: (Boolean) -> Unit): Switch = Switch(ctx).apply {
        fun tint(v: Boolean) {
            thumbTintList = ColorStateList.valueOf(if (v) p.accent else p.muted)
            trackTintList = ColorStateList.valueOf(if (v) p.accentSoft else p.border)
        }
        contentDescription = label
        isChecked = checked
        tint(checked)
        setOnCheckedChangeListener { _, v ->
            tint(v)
            onChange(v)
        }
    }

    /** Linha de menu: ícone opcional e rótulo, alvo de 52 dp. */
    fun menuRow(icon: Icon?, label: String, color: Int = p.text, onClick: () -> Unit): View = hbox().apply {
        minimumHeight = dp(52)
        setPadding(dp(8), 0, dp(8), 0)
        isClickable = true
        isFocusable = true
        background = ripple(shape(Color.TRANSPARENT, 12f))
        if (icon != null) addView(icon(icon, color, 22), LinearLayout.LayoutParams(dp(22), dp(22)).apply { marginEnd = dp(14) })
        addView(text(label, 15f, color))
        setOnClickListener { onClick() }
    }

    fun toast(msg: String) {
        Toast.makeText(ctx, msg, Toast.LENGTH_SHORT).show()
    }

    /** Versão discreta no canto: não captura toque nem foco e não cobre o conteúdo (as telas deixam margem embaixo). */
    fun versionBadge(insets: Rect, gravity: Int = Gravity.BOTTOM or Gravity.END): TextView = text(Format.buildLabel(BuildConfig.VERSION_NAME, BuildConfig.BUILT_AT), 10f, p.muted).apply {
        // Fundo da cor da página: ao rolar, o rótulo não se mistura com os botões dos cartões que passam por baixo.
        alpha = 0.9f
        background = shape(p.bg, 8f)
        setPadding(dp(6), dp(2), dp(6), dp(2))
        isClickable = false
        isFocusable = false
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        layoutParams = FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, gravity)
            .apply { setMargins(dp(10) + insets.left, 0, dp(10) + insets.right, dp(4) + insets.bottom) }
    }

    fun setIfChanged(t: TextView, s: CharSequence) {
        if (t.text.toString() != s.toString()) t.text = s
    }

    fun visible(v: View, show: Boolean) {
        val want = if (show) View.VISIBLE else View.GONE
        if (v.visibility != want) v.visibility = want
    }
}

/** Barra de progresso desenhada à mão (leve e com cantos redondos). */
class ProgressBarView(ctx: Context, private val ui: Ui) : View(ctx) {
    private val track = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = ui.p.surface2 }
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val rect = RectF()
    var percent = 0
        set(v) {
            val n = v.coerceIn(0, 100)
            if (n != field) {
                field = n
                invalidate()
            }
        }
    var color = ui.p.accent
        set(v) {
            if (v != field) {
                field = v
                invalidate()
            }
        }

    override fun onMeasure(w: Int, h: Int) = setMeasuredDimension(MeasureSpec.getSize(w), ui.dp(6))

    override fun onDraw(c: Canvas) {
        val r = height / 2f
        rect.set(0f, 0f, width.toFloat(), height.toFloat())
        c.drawRoundRect(rect, r, r, track)
        if (percent > 0) {
            val w = maxOf(height.toFloat(), width * percent / 100f)
            rect.set(0f, 0f, w, height.toFloat())
            fill.color = color
            c.drawRoundRect(rect, r, r, fill)
        }
    }
}

/**
 * Miniaturas dos arquivos recebidos (foto, vídeo, PDF: o que o sistema souber desenhar). Carrega fora da thread
 * principal e guarda em memória; o que não tem miniatura fica só com o ícone do tipo.
 */
class Thumbs private constructor(private val ctx: Context, private val px: Int) {
    private val cache = android.util.LruCache<String, android.graphics.Bitmap>(48)
    private val missing = HashSet<String>()
    private val pool = java.util.concurrent.Executors.newSingleThreadExecutor { r -> Thread(r, "thumbs").apply { isDaemon = true } }
    private val main = android.os.Handler(android.os.Looper.getMainLooper())

    companion object {
        private var one: Thumbs? = null

        /** Uma só por processo (a tela é recriada a cada troca de tema); só a thread principal chama. */
        fun of(ctx: Context, px: Int): Thumbs = one ?: Thumbs(ctx.applicationContext, px).also { one = it }
    }

    /** Chama `done` na thread principal, e só quando há miniatura. */
    fun load(uri: String, done: (android.graphics.Bitmap) -> Unit) {
        cache.get(uri)?.let { done(it); return }
        if (uri in missing) return
        pool.execute {
            val bmp = decode(android.net.Uri.parse(uri))
            main.post { if (bmp != null) { cache.put(uri, bmp); done(bmp) } else missing.add(uri) }
        }
    }

    private fun decode(uri: android.net.Uri): android.graphics.Bitmap? = try {
        ctx.contentResolver.loadThumbnail(uri, android.util.Size(px, px), null)
    } catch (_: Exception) {
        // Provedor sem miniatura pronta: tenta decodificar como imagem, já reduzida.
        try {
            android.graphics.ImageDecoder.decodeBitmap(android.graphics.ImageDecoder.createSource(ctx.contentResolver, uri)) { d, info, _ ->
                d.allocator = android.graphics.ImageDecoder.ALLOCATOR_SOFTWARE
                d.setTargetSampleSize(maxOf(1, minOf(info.size.width, info.size.height) / px))
            }
        } catch (_: Exception) {
            null
        }
    }
}

/** Linha de uma lista com chave estável: atualiza no lugar (um clique não se perde quando o progresso atualiza 4 vezes por segundo). */
abstract class RowView<T>(val view: View) {
    abstract fun bind(item: T)
}

class KeyedList<T>(private val box: LinearLayout, private val key: (T) -> String, private val make: (T) -> RowView<T>) {
    private val rows = LinkedHashMap<String, RowView<T>>()

    fun update(items: List<T>) {
        val seen = HashSet<String>()
        items.forEachIndexed { i, item ->
            val k = key(item)
            seen.add(k)
            val row = rows.getOrPut(k) { make(item) }
            row.bind(item)
            if (box.getChildAt(i) !== row.view) {
                (row.view.parent as? ViewGroup)?.removeView(row.view)
                box.addView(row.view, i)
            }
        }
        for (k in rows.keys.filter { it !in seen }) box.removeView(rows.remove(k)!!.view)
    }
}

/** Camadas por cima da tela (modal e gaveta): toque fora chama `onOutside`; o painel consome os toques dentro. */
class Overlay(private val ui: Ui, private val root: FrameLayout) {
    class Layer(val view: FrameLayout, val onOutside: () -> Unit, val drawer: Boolean, val sheet: Boolean = false)

    private val layers = ArrayList<Layer>()
    private var insets = Rect()

    fun setInsets(r: Rect) {
        insets = r
        layers.forEach { it.view.setPadding(r.left, r.top, r.right, r.bottom) }
    }

    fun modal(content: View, onOutside: () -> Unit): Layer = add(content, onOutside, false)

    /** Tela cheia por cima da principal (Ajustes): cobre tudo, sem "fora" para tocar; o Voltar chama `onBack`. */
    fun page(content: View, onBack: () -> Unit): Layer = add(content, onBack, true, page = true)

    /** Folha que sobe da borda de baixo (menus e "Enviar para…"). */
    fun sheet(content: View, onOutside: () -> Unit): Layer = add(content, onOutside, false, sheet = true)

    private fun add(content: View, onOutside: () -> Unit, drawer: Boolean, sheet: Boolean = false, page: Boolean = false): Layer {
        val layer = FrameLayout(ui.ctx).apply {
            setBackgroundColor(if (page) ui.p.bg else ui.p.scrim)
            setPadding(insets.left, insets.top, insets.right, insets.bottom)
            isClickable = true
            // Na página cheia não há "fora": a faixa das barras do sistema não pode fechar a tela.
            if (!page) setOnClickListener { onOutside() }
            alpha = 0f
            // Acima de qualquer filho com sombra (o FAB tem elevação e furaria a camada).
            translationZ = ui.dpf(24f)
        }
        val metrics = ui.ctx.resources.displayMetrics
        val panelW = if (page) ViewGroup.LayoutParams.MATCH_PARENT else if (sheet) minOf(ui.dp(560), metrics.widthPixels) else if (drawer) minOf(ui.dp(380), (metrics.widthPixels * 0.9f).toInt()) else minOf(ui.dp(420), metrics.widthPixels - ui.dp(32))
        content.isClickable = true
        layer.addView(
            content,
            FrameLayout.LayoutParams(panelW, if (drawer) ViewGroup.LayoutParams.MATCH_PARENT else ViewGroup.LayoutParams.WRAP_CONTENT, if (sheet) Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL else if (drawer) Gravity.END else Gravity.CENTER)
                .apply { if (!drawer && !sheet) setMargins(ui.dp(16), ui.dp(16), ui.dp(16), ui.dp(16)) },
        )
        root.addView(layer, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        val l = Layer(layer, onOutside, drawer, sheet)
        layers.add(l)
        animate(l, true)
        return l
    }

    fun close(l: Layer) {
        if (!layers.remove(l)) return
        animate(l, false) { root.removeView(l.view) }
    }

    /** Botão Voltar: fecha a camada de cima pelo mesmo caminho do toque fora (pode pedir confirmação). */
    fun back(): Boolean {
        val top = layers.lastOrNull() ?: return false
        top.onOutside()
        return true
    }

    private fun animate(l: Layer, show: Boolean, end: () -> Unit = {}) {
        val panel = l.view.getChildAt(0)
        val shift = if (l.drawer) ui.dp(48).toFloat() else if (l.sheet) ui.dp(64).toFloat() else ui.dp(16).toFloat()
        ValueAnimator.ofFloat(if (show) 0f else 1f, if (show) 1f else 0f).apply {
            duration = 160
            addUpdateListener {
                val v = it.animatedValue as Float
                l.view.alpha = v
                if (l.drawer) panel.translationX = (1 - v) * shift else panel.translationY = (1 - v) * shift
            }
            addListener(object : android.animation.AnimatorListenerAdapter() {
                override fun onAnimationEnd(a: android.animation.Animator) = end()
            })
            start()
        }
    }
}

/** Barras do sistema transparentes, conteúdo por baixo e ícones claros ou escuros conforme o tema. */
object Edge {
    @Suppress("DEPRECATION")
    fun setup(window: Window, dark: Boolean) {
        window.statusBarColor = Color.TRANSPARENT
        window.navigationBarColor = Color.TRANSPARENT
        if (Build.VERSION.SDK_INT >= 30) {
            window.setDecorFitsSystemWindows(false)
            val light = android.view.WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or android.view.WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
            // `window.insetsController` antes do setContentView dá NPE (a DecorView ainda não existe);
            // `decorView` cria a DecorView na hora.
            window.decorView.windowInsetsController?.setSystemBarsAppearance(if (dark) 0 else light, light)
        } else {
            var f = View.SYSTEM_UI_FLAG_LAYOUT_STABLE or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
            if (!dark) f = f or View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
            window.decorView.systemUiVisibility = f
        }
    }

    @Suppress("DEPRECATION")
    fun rect(w: WindowInsets): Rect =
        if (Build.VERSION.SDK_INT >= 30) {
            val s = w.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
            val ime = w.getInsets(WindowInsets.Type.ime())
            Rect(s.left, s.top, s.right, maxOf(s.bottom, ime.bottom))
        } else {
            Rect(w.systemWindowInsetLeft, w.systemWindowInsetTop, w.systemWindowInsetRight, w.systemWindowInsetBottom)
        }

    /** O sistema está no tema escuro? */
    fun systemDark(ctx: Context): Boolean =
        (ctx.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES
}

/** TextWatcher que só reage ao texto final. */
fun watcher(f: () -> Unit) = object : TextWatcher {
    override fun beforeTextChanged(s: CharSequence?, st: Int, c: Int, a: Int) {}
    override fun onTextChanged(s: CharSequence?, st: Int, b: Int, c: Int) {}
    override fun afterTextChanged(s: Editable?) = f()
}

enum class Icon { LAPTOP, PHONE, GEAR, PLUS, MORE, SEND, DOWN, UP, FOLDER, FILE, BACK, CLOSE, CHEVRON, IMAGE, VIDEO, AUDIO, DOC, ARCHIVE, STACK }

/** Ícones de traço desenhados à mão (sem arquivos de imagem): leves, tingidos pelo tema e do tamanho pedido. */
class IconView(ctx: Context, private val kind: Icon, color: Int, private val stroke: Float) : View(ctx) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        this.color = color
        style = Paint.Style.STROKE
        strokeWidth = stroke
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val path = android.graphics.Path()
    private val r = RectF()

    override fun onDraw(c: Canvas) {
        val u = minOf(width, height) / 24f
        c.save()
        c.translate((width - 24 * u) / 2f, (height - 24 * u) / 2f)
        c.scale(u, u)
        paint.strokeWidth = stroke / u
        path.reset()
        fun line(x1: Float, y1: Float, x2: Float, y2: Float) { path.moveTo(x1, y1); path.lineTo(x2, y2) }
        when (kind) {
            Icon.LAPTOP -> { r.set(4f, 5f, 20f, 16f); path.addRoundRect(r, 1.5f, 1.5f, android.graphics.Path.Direction.CW); line(2f, 19.5f, 22f, 19.5f) }
            Icon.PHONE -> { r.set(7f, 2.5f, 17f, 21.5f); path.addRoundRect(r, 2.5f, 2.5f, android.graphics.Path.Direction.CW); line(10.5f, 18.5f, 13.5f, 18.5f) }
            Icon.GEAR -> {
                path.addCircle(12f, 12f, 3.2f, android.graphics.Path.Direction.CW)
                path.addCircle(12f, 12f, 7.2f, android.graphics.Path.Direction.CW)
                for (i in 0 until 8) {
                    val a = Math.toRadians(i * 45.0)
                    val cs = Math.cos(a).toFloat()
                    val sn = Math.sin(a).toFloat()
                    line(12f + cs * 7.2f, 12f + sn * 7.2f, 12f + cs * 9.8f, 12f + sn * 9.8f)
                }
            }
            Icon.PLUS -> { line(12f, 5f, 12f, 19f); line(5f, 12f, 19f, 12f) }
            Icon.MORE -> { paint.style = Paint.Style.FILL; for (y in floatArrayOf(5f, 12f, 19f)) c.drawCircle(12f, y, 1.8f, paint) }
            Icon.SEND -> { path.moveTo(21f, 3f); path.lineTo(3f, 10.5f); path.lineTo(10f, 13f); path.lineTo(12.5f, 20f); path.close(); line(21f, 3f, 10f, 13f) }
            Icon.DOWN -> { line(12f, 4f, 12f, 16f); line(6.5f, 10.5f, 12f, 16f); line(17.5f, 10.5f, 12f, 16f); line(5f, 20f, 19f, 20f) }
            Icon.UP -> { line(12f, 17f, 12f, 5f); line(6.5f, 10.5f, 12f, 5f); line(17.5f, 10.5f, 12f, 5f); line(5f, 20f, 19f, 20f) }
            Icon.FOLDER -> { path.moveTo(3f, 7f); path.lineTo(3f, 18f); path.lineTo(21f, 18f); path.lineTo(21f, 8f); path.lineTo(12f, 8f); path.lineTo(10f, 5.5f); path.lineTo(4.5f, 5.5f); path.close() }
            Icon.FILE -> { path.moveTo(6f, 3f); path.lineTo(14f, 3f); path.lineTo(19f, 8f); path.lineTo(19f, 21f); path.lineTo(6f, 21f); path.close(); line(14f, 3f, 14f, 8f); line(14f, 8f, 19f, 8f) }
            Icon.BACK -> { line(15f, 5f, 8f, 12f); line(8f, 12f, 15f, 19f) }
            Icon.CLOSE -> { line(6f, 6f, 18f, 18f); line(18f, 6f, 6f, 18f) }
            Icon.CHEVRON -> { line(9f, 5f, 16f, 12f); line(16f, 12f, 9f, 19f) }
            Icon.IMAGE -> {
                r.set(3f, 5f, 21f, 19f); path.addRoundRect(r, 2f, 2f, android.graphics.Path.Direction.CW)
                path.addCircle(8.5f, 9.8f, 1.5f, android.graphics.Path.Direction.CW)
                path.moveTo(3.5f, 17f); path.lineTo(9f, 12.5f); path.lineTo(13f, 16f); path.lineTo(16f, 13.5f); path.lineTo(20.5f, 17.5f)
            }
            Icon.VIDEO -> {
                r.set(3f, 5f, 21f, 19f); path.addRoundRect(r, 2f, 2f, android.graphics.Path.Direction.CW)
                path.moveTo(10f, 9f); path.lineTo(15.5f, 12f); path.lineTo(10f, 15f); path.close()
            }
            Icon.AUDIO -> {
                line(9f, 17f, 9f, 5.5f); line(9f, 5.5f, 19f, 3.5f); line(19f, 3.5f, 19f, 15.5f)
                path.addCircle(6.8f, 17f, 2.2f, android.graphics.Path.Direction.CW)
                path.addCircle(16.8f, 15.5f, 2.2f, android.graphics.Path.Direction.CW)
            }
            Icon.DOC -> {
                path.moveTo(6f, 3f); path.lineTo(14f, 3f); path.lineTo(19f, 8f); path.lineTo(19f, 21f); path.lineTo(6f, 21f); path.close()
                line(14f, 3f, 14f, 8f); line(14f, 8f, 19f, 8f); line(9f, 13f, 16f, 13f); line(9f, 17f, 16f, 17f)
            }
            Icon.ARCHIVE -> {
                r.set(3.5f, 4f, 20.5f, 8.5f); path.addRoundRect(r, 1f, 1f, android.graphics.Path.Direction.CW)
                path.moveTo(5f, 8.5f); path.lineTo(5f, 20f); path.lineTo(19f, 20f); path.lineTo(19f, 8.5f)
                line(10f, 12.5f, 14f, 12.5f)
            }
            Icon.STACK -> {
                r.set(8f, 3f, 20f, 17f); path.addRoundRect(r, 2f, 2f, android.graphics.Path.Direction.CW)
                path.moveTo(4f, 7.5f); path.lineTo(4f, 19f); path.quadTo(4f, 21f, 6f, 21f); path.lineTo(15.5f, 21f)
            }
        }
        if (kind != Icon.MORE) c.drawPath(path, paint)
        c.restore()
    }
}

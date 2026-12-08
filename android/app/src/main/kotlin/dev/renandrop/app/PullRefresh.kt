package dev.renandrop.app

import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ScrollView

/** Puxar para atualizar sem AndroidX: com a lista no topo, arrastar para baixo além do limite chama `onRefresh`. */
class PullRefresh(ui: Ui, private val scroll: ScrollView, private val onRefresh: () -> Unit) : FrameLayout(ui.ctx) {
    private val label = ui.muted("Procurando aparelhos…", 12f).apply {
        gravity = Gravity.CENTER
        alpha = 0f
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }
    private val slop = ViewConfiguration.get(ui.ctx).scaledTouchSlop
    private val trigger = ui.dp(72).toFloat()
    private val maxPull = ui.dp(110).toFloat()
    private var downY = 0f
    private var pulling = false
    private var pull = 0f

    init {
        addView(label, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(40), Gravity.TOP))
        addView(scroll, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
    }

    override fun onInterceptTouchEvent(e: MotionEvent): Boolean {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downY = e.y
                pulling = false
            }
            MotionEvent.ACTION_MOVE -> if (!pulling && e.y - downY > slop && !scroll.canScrollVertically(-1)) {
                pulling = true
                downY = e.y
            }
        }
        return pulling
    }

    override fun onTouchEvent(e: MotionEvent): Boolean {
        when (e.actionMasked) {
            MotionEvent.ACTION_MOVE -> if (pulling) {
                pull = ((e.y - downY) * 0.5f).coerceIn(0f, maxPull)
                scroll.translationY = pull
                label.alpha = pull / trigger
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> if (pulling) {
                pulling = false
                val fire = e.actionMasked == MotionEvent.ACTION_UP && pull >= trigger
                if (fire) onRefresh()
                scroll.animate().translationY(0f).setDuration(200).start()
                label.animate().alpha(0f).setStartDelay(if (fire) 900L else 0L).setDuration(200).start()
                pull = 0f
                if (e.actionMasked == MotionEvent.ACTION_UP) performClick()
            }
        }
        return true
    }

    override fun performClick(): Boolean = super.performClick()
}

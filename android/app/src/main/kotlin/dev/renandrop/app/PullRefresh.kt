package dev.renandrop.app

import android.os.Bundle
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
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
    private var multi = false

    init {
        // Alternativa ao gesto para TalkBack e teclado.
        accessibilityDelegate = object : AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                info.addAction(AccessibilityNodeInfo.AccessibilityAction(R_ID_REFRESH, "Procurar de novo"))
            }

            override fun performAccessibilityAction(host: View, action: Int, args: Bundle?): Boolean {
                if (action == R_ID_REFRESH) {
                    onRefresh()
                    return true
                }
                return super.performAccessibilityAction(host, action, args)
            }
        }
        addView(label, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(40), Gravity.TOP))
        addView(scroll, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
    }

    override fun onInterceptTouchEvent(e: MotionEvent): Boolean {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downY = e.y
                pulling = false
                multi = false
            }
            // Segundo dedo: não é um puxão (zoom, rolagem com dois dedos).
            MotionEvent.ACTION_POINTER_DOWN -> {
                multi = true
                if (pulling) release(false)
                return false
            }
            MotionEvent.ACTION_MOVE -> if (!multi && !pulling && e.y - downY > slop && !scroll.canScrollVertically(-1)) {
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
            // Dois dedos cancelam o puxão; levantar um deles não o retoma (só um novo toque).
            MotionEvent.ACTION_POINTER_DOWN -> {
                multi = true
                if (pulling) release(false)
            }
            MotionEvent.ACTION_POINTER_UP -> Unit
            MotionEvent.ACTION_CANCEL -> if (pulling) release(false)
            MotionEvent.ACTION_UP -> if (pulling) release(pull >= trigger)
        }
        return true
    }

    private fun release(fire: Boolean) {
        pulling = false
        if (fire) onRefresh()
        scroll.animate().translationY(0f).setDuration(200).start()
        label.animate().alpha(0f).setStartDelay(if (fire) 900L else 0L).setDuration(200).start()
        pull = 0f
    }

    private companion object {
        val R_ID_REFRESH = View.generateViewId()
    }
}

package com.akaineko.markii

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.os.SystemClock
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.min

/**
 * Extra monitor: shows the PC's virtual screen (frames from /v1/screen) and turns
 * touches into the mouse on that screen:
 *   tap = click · drag = hold the left button · hold still = right click ·
 *   two fingers up / down = scroll wheel.
 */
class MonitorView(context: Context) : View(context) {
    var pal: Palette = Themes.fixed[0]
        set(v) { field = v; invalidate() }
    /** Shown instead of the screen (switch off on the PC, no driver, connecting...). */
    var message: String? = null
        set(v) { field = v; invalidate() }
    /** (type, x 0-1, y 0-1, wheel steps) -> sent to the PC. */
    var onInput: ((String, Float, Float, Float) -> Unit)? = null
    /** Small line at the bottom while the first frames arrive. */
    var hint: String? = "Toque = clique · arraste = segurar · segure parado = botão direito · 2 dedos = rolar · Voltar = sair"

    private val d = resources.displayMetrics.density
    private fun dp(v: Float) = v * d
    private val p = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private val text = Paint(Paint.ANTI_ALIAS_FLAG).apply { textAlign = Paint.Align.CENTER }
    private var frame: Bitmap? = null
    private val src = Rect()
    private val dst = RectF()
    private var firstFrameAt = 0L

    /** Called on the UI thread with the newest decoded frame. */
    fun show(b: Bitmap) {
        if (frame == null) firstFrameAt = SystemClock.uptimeMillis()
        frame = b
        message = null
        invalidate()
    }

    fun clear() {
        frame = null
        invalidate()
    }

    override fun onDraw(c: Canvas) {
        c.drawColor(0xFF000000.toInt())
        val f = frame
        val msg = message
        if (f != null && msg == null) {
            val k = min(width / f.width.toFloat(), height / f.height.toFloat())
            val w = f.width * k
            val h = f.height * k
            dst.set((width - w) / 2, (height - h) / 2, (width + w) / 2, (height + h) / 2)
            src.set(0, 0, f.width, f.height)
            c.drawBitmap(f, src, dst, p)
            val hn = hint
            if (hn != null && SystemClock.uptimeMillis() - firstFrameAt < 6000) {
                text.textSize = dp(14f)
                text.color = 0xCCFFFFFF.toInt()
                p.color = 0x99000000.toInt()
                val tw = text.measureText(hn) + dp(24f)
                c.drawRoundRect(RectF(width / 2 - tw / 2, height - dp(52f), width / 2 + tw / 2, height - dp(20f)), dp(16f), dp(16f), p)
                c.drawText(hn, width / 2f, height - dp(31f), text)
                postInvalidateDelayed(1000)
            }
            return
        }
        text.textSize = dp(17f)
        text.color = pal.muted
        var y = height / 2f - dp(13f) * ((msg ?: "").count { it == '\n' })
        for (l in (msg ?: "Ligando o monitor extra no PC…").split('\n')) {
            c.drawText(l, width / 2f, y, text)
            y += dp(26f)
        }
    }

    // ---------------------------------------------------------------- touch
    private var downX = 0f
    private var downY = 0f
    private var dragging = false
    private var consumed = false
    private var scrolling = false
    private var scrollY = 0f
    private var lastMove = 0L
    private val slop get() = dp(12f)

    private fun nx(x: Float) = if (dst.width() > 0) ((x - dst.left) / dst.width()).coerceIn(0f, 1f) else 0.5f
    private fun ny(y: Float) = if (dst.height() > 0) ((y - dst.top) / dst.height()).coerceIn(0f, 1f) else 0.5f
    private fun send(t: String, x: Float, y: Float, wheel: Float = 0f) = onInput?.invoke(t, nx(x), ny(y), wheel)

    private val longPress = Runnable {
        if (!dragging && !scrolling && !consumed) {
            consumed = true
            performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            send("right", downX, downY)
        }
    }

    override fun onTouchEvent(e: MotionEvent): Boolean {
        if (frame == null || message != null) return true
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downX = e.x; downY = e.y
                dragging = false; consumed = false; scrolling = false
                send("move", e.x, e.y)
                postDelayed(longPress, 550)
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                removeCallbacks(longPress)
                if (dragging) { send("up", e.x, e.y); dragging = false }
                scrolling = true
                consumed = true
                scrollY = (e.getY(0) + e.getY(1)) / 2
            }
            MotionEvent.ACTION_MOVE -> {
                if (scrolling && e.pointerCount >= 2) {
                    val y = (e.getY(0) + e.getY(1)) / 2
                    val steps = ((y - scrollY) / dp(36f)).toInt()
                    if (steps != 0) {
                        send("scroll", (e.getX(0) + e.getX(1)) / 2, y, steps.toFloat())
                        scrollY += steps * dp(36f)
                    }
                } else if (!scrolling && !consumed) {
                    if (!dragging && hypot(e.x - downX, e.y - downY) > slop) {
                        removeCallbacks(longPress)
                        dragging = true
                        send("down", downX, downY)
                    }
                    val now = SystemClock.uptimeMillis()
                    if (dragging && now - lastMove >= 33) {
                        lastMove = now
                        send("move", e.x, e.y)
                    }
                }
            }
            MotionEvent.ACTION_UP -> {
                removeCallbacks(longPress)
                when {
                    dragging -> send("up", e.x, e.y)
                    !consumed && !scrolling && abs(e.x - downX) <= slop && abs(e.y - downY) <= slop -> {
                        performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
                        send("click", downX, downY)
                    }
                }
                dragging = false
                scrolling = false
                performClick()
            }
            MotionEvent.ACTION_CANCEL -> {
                removeCallbacks(longPress)
                if (dragging) send("up", downX, downY)
                dragging = false
                scrolling = false
            }
        }
        return true
    }

    override fun performClick(): Boolean {
        super.performClick()
        return true
    }
}

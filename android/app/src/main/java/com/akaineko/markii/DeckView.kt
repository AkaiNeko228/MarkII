package com.akaineko.markii

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Typeface
import android.os.SystemClock
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import kotlin.math.ceil
import kotlin.math.max
import kotlin.math.min

/** One button of the PC's deck.json, as the PC describes it (never what it does). */
data class DeckButton(val id: String, val label: String, val icon: String, val color: String)

/**
 * Stream deck: a strip with the PC's live numbers and a grid of big buttons.
 * Drawn on a Canvas only (no extra libraries), so it runs from Android 4.4 up.
 */
class DeckView(context: Context) : View(context) {
    companion object {
        /** Every icon this view draws ("" = first letter of the name). */
        val ICONS = listOf(
            "play", "next", "prev", "stop", "vol_up", "vol_down", "mute", "mic",
            "shot", "tasks", "desktop", "folder", "app", "calc", "link", "keys",
            "game", "music", "chat", "rgb", "lock", "",
        )
    }

    var pal: Palette = Themes.fixed[0]
        set(v) { field = v; invalidate() }
    var buttons: List<DeckButton> = emptyList()
        set(v) { if (v != field) { field = v; flashes.clear(); layoutCells() }; invalidate() }
    var columns = 5
        set(v) { if (v != field) { field = v.coerceIn(1, 8); layoutCells() }; invalidate() }
    var snap: Snap? = null
        set(v) { field = v; invalidate() }
    /** Shown instead of the grid (deck off on the PC, old PC version, no connection...). */
    var message: String? = null
        set(v) { field = v; invalidate() }
    var status = ""
        set(v) { field = v; invalidate() }
    var onPress: ((DeckButton) -> Unit)? = null

    // ---- look (Ajustes > Aparência do deck); all local to this device
    /** Strip with the PC numbers and the clock (always shown while editing). */
    var showHeader = true
        set(v) { field = v; layoutCells(); invalidate() }
    var showLabels = true
        set(v) { field = v; invalidate() }
    /** 0 rounded, 1 square, 2 round. */
    var shape = 0
        set(v) { field = v; invalidate() }
    var textScale = 1f
        set(v) { field = v; invalidate() }
    /** false = every button in the theme color instead of its own. */
    var useColors = true
        set(v) { field = v; invalidate() }
    var haptics = true
    /** Highlights one button (icon picker in the editor). */
    var selectedId: String? = null
        set(v) { field = v; invalidate() }

    // ---- edit mode
    /** Shows the "✎ Editar" chip in the strip. */
    var showEditChip = false
        set(v) { field = v; invalidate() }
    /** Taps open the editor instead of pressing; a "+" key adds a button. */
    var editing = false
        set(v) { if (v != field) { field = v; layoutCells() }; invalidate() }
    /** Index of the button to edit; buttons.size = the "+" key (new button). */
    var onEdit: ((Int) -> Unit)? = null
    /** The chip in the strip (start / finish editing). */
    var onEditToggle: (() -> Unit)? = null
    /** Long press on a button outside edit mode. */
    var onLongPress: ((Int) -> Unit)? = null
    private val editChip = RectF()
    private val longPress = Runnable {
        val i = down
        if (i >= 0 && i < buttons.size && !editing) {
            down = -1
            longFired = true
            if (haptics) performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            invalidate()
            onLongPress?.invoke(i)
        }
    }
    private var longFired = false

    private val d = resources.displayMetrics.density
    private fun dp(v: Float) = v * d
    private val p = Paint(Paint.ANTI_ALIAS_FLAG)
    private val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeCap = Paint.Cap.ROUND; strokeJoin = Paint.Join.ROUND }
    private val text = Paint(Paint.ANTI_ALIAS_FLAG).apply { textAlign = Paint.Align.CENTER }
    private val bold = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
    private val r = RectF()
    private val path = Path()
    private var cells = listOf<RectF>()
    private var down = -1
    /** Button index -> (time of the press, worked?) for the flash after a press. */
    private val flashes = HashMap<Int, Pair<Long, Boolean>>()

    init {
        isHapticFeedbackEnabled = true
    }

    /** Called by the activity when the PC answered a press. */
    fun result(id: String, ok: Boolean) {
        val i = buttons.indexOfFirst { it.id == id }
        if (i >= 0) flashes[i] = SystemClock.uptimeMillis() to ok
        invalidate()
    }

    private fun parse(c: String, fallback: Int): Int = runCatching { Color.parseColor(c.trim()) }.getOrDefault(fallback)

    private val headerH get() = if (showHeader || editing) dp(64f) else 0f
    /** Cells drawn: the buttons, plus the "+" key while editing. */
    private val cellCount get() = buttons.size + if (editing && buttons.size < 40) 1 else 0

    private fun layoutCells() {
        val n = cellCount
        if (n == 0 || width == 0) { cells = emptyList(); return }
        val landscape = width > height
        var cols = if (landscape) columns else min(columns, if (width > dp(560f)) 4 else 3)
        cols = min(cols, n).coerceAtLeast(1)
        val rows = ceil(n / cols.toFloat()).toInt()
        val pad = dp(14f)
        val gap = dp(12f)
        val top = headerH + if (headerH > 0) dp(6f) else pad
        val w = (width - pad * 2 - gap * (cols - 1)) / cols
        val h0 = (height - top - pad - gap * (rows - 1)) / rows
        // square-ish keys, centered, never taller than 1.15x their width
        val h = min(h0, w * 1.15f)
        val gridH = h * rows + gap * (rows - 1)
        val y0 = top + max(0f, (height - top - pad - gridH) / 2)
        cells = (0 until n).map { i ->
            val cx = i % cols
            val cy = i / cols
            // last row centered when it is not full
            val inRow = if (cy == rows - 1) n - cy * cols else cols
            val x0 = pad + (cols - inRow) * (w + gap) / 2
            RectF(x0 + cx * (w + gap), y0 + cy * (h + gap), x0 + cx * (w + gap) + w, y0 + cy * (h + gap) + h)
        }
    }

    override fun onSizeChanged(w: Int, h: Int, ow: Int, oh: Int) {
        super.onSizeChanged(w, h, ow, oh)
        layoutCells()
    }

    override fun onDraw(c: Canvas) {
        c.drawColor(pal.bg)
        if (headerH > 0) drawHeader(c)
        val msg = message
        if (msg != null || (buttons.isEmpty() && !editing)) {
            text.typeface = Typeface.DEFAULT
            text.color = pal.muted
            text.textSize = dp(17f)
            val lines = wrap(msg ?: "Nenhum botão no deck.json do PC.", width - dp(64f), text)
            var y = height / 2f - (lines.size - 1) * dp(13f)
            for (l in lines) { c.drawText(l, width / 2f, y, text); y += dp(26f) }
            return
        }
        if (cells.size != cellCount) layoutCells()
        val now = SystemClock.uptimeMillis()
        var animating = false
        if (editing && buttons.size < 40) cells.getOrNull(buttons.size)?.let { cell ->
            // the "+" key: dashed outline, adds a button
            val pressed = down == buttons.size
            r.set(cell)
            val rad = radius(r)
            p.style = Paint.Style.FILL
            p.color = if (pressed) Palette.mix(pal.amber, pal.panel2, 0.3) else pal.bg
            c.drawRoundRect(r, rad, rad, p)
            stroke.color = pal.amber
            stroke.strokeWidth = dp(2f)
            stroke.pathEffect = dash
            c.drawRoundRect(r, rad, rad, stroke)
            stroke.pathEffect = null
            val s = min(r.width(), r.height()) * 0.16f
            stroke.strokeWidth = dp(4f)
            c.drawLine(r.centerX() - s, r.centerY() - dp(8f), r.centerX() + s, r.centerY() - dp(8f), stroke)
            c.drawLine(r.centerX(), r.centerY() - dp(8f) - s, r.centerX(), r.centerY() - dp(8f) + s, stroke)
            text.typeface = bold
            text.textSize = dp(14f) * textScale
            text.color = pal.amber
            c.drawText("Novo botão", r.centerX(), r.centerY() + s + dp(14f), text)
        }
        buttons.forEachIndexed { i, b ->
            val cell = cells.getOrNull(i) ?: return@forEachIndexed
            val accent = if (useColors) parse(b.color, pal.amber) else pal.amber
            val pressed = i == down
            val inset = if (pressed) dp(3f) else 0f
            r.set(cell.left + inset, cell.top + inset, cell.right - inset, cell.bottom - inset)
            val rad = radius(r)
            // body: panel tinted with the button color, brighter while pressed / flashing
            var k = if (pressed) 0.42 else 0.13
            val fl = flashes[i]
            if (fl != null) {
                val t = (now - fl.first) / 450.0
                if (t < 1) {
                    k = max(k, 0.5 * (1 - t))
                    animating = true
                } else flashes.remove(i)
            }
            val failed = fl != null && !fl.second && now - fl.first < 450
            p.style = Paint.Style.FILL
            p.color = Palette.mix(if (failed) pal.red else accent, pal.panel2, k)
            c.drawRoundRect(r, rad, rad, p)
            // top glow line
            stroke.color = Palette.mix(accent, pal.panel2, if (pressed) 1.0 else 0.75)
            stroke.strokeWidth = dp(2f)
            if (r.width() > rad * 2 + dp(8f)) {
                path.reset()
                path.moveTo(r.left + rad, r.top + dp(1f))
                path.lineTo(r.right - rad, r.top + dp(1f))
                c.drawPath(path, stroke)
            }
            p.style = Paint.Style.STROKE
            p.strokeWidth = dp(1f)
            p.color = Palette.mix(accent, pal.line, 0.25)
            c.drawRoundRect(r, rad, rad, p)
            p.style = Paint.Style.FILL
            if (b.id == selectedId) {
                p.style = Paint.Style.STROKE
                p.strokeWidth = dp(3f)
                p.color = pal.amber
                c.drawRoundRect(r, rad, rad, p)
                p.style = Paint.Style.FILL
            }
            // icon + label
            val s = min(r.width(), r.height())
            val labelSize = (s * 0.12f).coerceIn(dp(12f), dp(17f)) * textScale
            val iconSize = s * if (showLabels) 0.36f else 0.48f
            val icy = if (showLabels) r.centerY() - labelSize * 0.8f else r.centerY()
            drawIcon(c, b, r.centerX(), icy, iconSize, if (pressed) pal.text else accent)
            if (showLabels) {
                text.typeface = bold
                text.textSize = labelSize
                text.color = pal.text
                val lines = wrap(b.label, r.width() - dp(14f), text).take(2)
                var ly = icy + iconSize * 0.62f + labelSize * 1.15f
                for (l in lines) { c.drawText(l, r.centerX(), ly, text); ly += labelSize * 1.2f }
            }
            if (editing) {
                // pencil badge: tap edits
                val bx = r.right - dp(16f)
                val by = r.top + dp(16f)
                p.color = pal.amber
                c.drawCircle(bx, by, dp(11f), p)
                stroke.color = pal.bg
                stroke.strokeWidth = dp(2f)
                c.drawLine(bx - dp(4f), by + dp(4f), bx + dp(4f), by - dp(4f), stroke)
            }
        }
        if (animating) postInvalidateOnAnimation()
    }

    private val dash by lazy { android.graphics.DashPathEffect(floatArrayOf(dp(8f), dp(6f)), 0f) }

    private fun radius(r: RectF) = when (shape) {
        1 -> dp(4f)
        2 -> min(r.width(), r.height()) / 2
        else -> dp(18f)
    }

    private fun drawHeader(c: Canvas) {
        val s = snap
        p.style = Paint.Style.FILL
        p.color = pal.panel
        c.drawRect(0f, 0f, width.toFloat(), headerH, p)
        p.color = pal.line
        c.drawRect(0f, headerH - dp(1f), width.toFloat(), headerH, p)
        val y = headerH / 2 + dp(6f)
        text.textAlign = Paint.Align.LEFT
        text.typeface = bold
        text.textSize = dp(18f)
        text.color = pal.amber
        var x = dp(18f)
        c.drawText("MARK II", x, y, text)
        x += text.measureText("MARK II") + dp(18f)
        // clock width + edit chip, so the numbers stop before them
        text.textSize = dp(20f)
        val clockW = text.measureText("00:00")
        editChip.setEmpty()
        if (showEditChip || editing) {
            val label = if (editing) "✓ Concluir" else "✎ Editar"
            text.textSize = dp(14f)
            val w = text.measureText(label) + dp(28f)
            val right = width - dp(18f) - clockW - dp(16f)
            editChip.set(right - w, headerH / 2 - dp(17f), right, headerH / 2 + dp(17f))
            p.color = if (editing) pal.amber else pal.panel2
            c.drawRoundRect(editChip, dp(17f), dp(17f), p)
            text.textAlign = Paint.Align.CENTER
            text.color = if (editing) pal.bg else pal.text
            c.drawText(label, editChip.centerX(), editChip.centerY() + dp(5f), text)
            text.textAlign = Paint.Align.LEFT
        }
        val limit = if (editChip.isEmpty) width - dp(160f) else editChip.left - dp(60f)
        if (editing) {
            text.typeface = Typeface.DEFAULT
            text.textSize = dp(14f)
            text.color = pal.muted
            val hint = wrap("Toque num botão para mudar, ou em + para criar", limit - x + dp(60f), text).firstOrNull() ?: ""
            c.drawText(hint, x, y, text)
        } else if (s == null) {
            text.typeface = Typeface.DEFAULT
            text.textSize = dp(14f)
            text.color = pal.muted
            c.drawText(status, x, y, text)
        } else {
            val items = listOfNotNull(
                Triple("CPU", "%.0f%%".format(s.cpuLoad) + (s.cpuTemp?.let { " %.0f°".format(it) } ?: ""), pal.tempCol(s.cpuTemp)),
                s.gpuLoad?.let { Triple("GPU", "%.0f%%".format(it) + (s.gpuTemp?.let { t -> " %.0f°".format(t) } ?: ""), pal.tempCol(s.gpuTemp)) },
                Triple("RAM", "%.0f%%".format(s.ramPct), if (s.ramPct >= 90) pal.red else pal.text),
                Triple("↓", PanelView.rate(s.netRx), pal.cyan),
            )
            for ((k, v, col) in items) {
                if (x > limit) break
                text.typeface = Typeface.DEFAULT
                text.textSize = dp(12f)
                text.color = pal.muted
                c.drawText(k, x, y, text)
                x += text.measureText(k) + dp(6f)
                text.typeface = bold
                text.textSize = dp(16f)
                text.color = col
                c.drawText(v, x, y, text)
                x += text.measureText(v) + dp(20f)
            }
            if (s.alerts.isNotEmpty() && x < limit - dp(40f)) {
                text.typeface = bold
                text.textSize = dp(14f)
                text.color = pal.red
                c.drawText("⚠ " + s.alerts.first(), x, y, text)
            }
        }
        // clock on the right
        text.textAlign = Paint.Align.RIGHT
        text.typeface = bold
        text.textSize = dp(20f)
        text.color = pal.text
        val cal = java.util.Calendar.getInstance()
        c.drawText("%02d:%02d".format(cal.get(java.util.Calendar.HOUR_OF_DAY), cal.get(java.util.Calendar.MINUTE)), width - dp(18f), y, text)
        text.textAlign = Paint.Align.CENTER
    }

    private fun wrap(s: String, maxW: Float, paint: Paint): List<String> {
        val out = mutableListOf<String>()
        var line = ""
        for (w in s.split(' ')) {
            val t = if (line.isEmpty()) w else "$line $w"
            if (paint.measureText(t) <= maxW || line.isEmpty()) line = t else { out.add(line); line = w }
        }
        if (line.isNotEmpty()) out.add(line)
        return out.map { l ->
            if (paint.measureText(l) <= maxW) l
            else { var x = l; while (x.length > 1 && paint.measureText("$x…") > maxW) x = x.dropLast(1); "$x…" }
        }
    }

    // ---------------------------------------------------------------- icons
    private fun drawIcon(c: Canvas, b: DeckButton, cx: Float, cy: Float, s: Float, color: Int) {
        val h = s / 2
        stroke.color = color
        stroke.strokeWidth = max(dp(2.5f), s * 0.085f)
        p.style = Paint.Style.FILL
        p.color = color
        fun tri(x0: Float, y0: Float, x1: Float, y1: Float, x2: Float, y2: Float) {
            path.reset(); path.moveTo(x0, y0); path.lineTo(x1, y1); path.lineTo(x2, y2); path.close(); c.drawPath(path, p)
        }
        fun speaker(x: Float) {
            path.reset()
            path.moveTo(x - h * 0.9f, cy - h * 0.3f)
            path.lineTo(x - h * 0.45f, cy - h * 0.3f)
            path.lineTo(x, cy - h * 0.75f)
            path.lineTo(x, cy + h * 0.75f)
            path.lineTo(x - h * 0.45f, cy + h * 0.3f)
            path.lineTo(x - h * 0.9f, cy + h * 0.3f)
            path.close()
            c.drawPath(path, p)
        }
        when (b.icon) {
            "play" -> {
                tri(cx - h * 0.85f, cy - h * 0.7f, cx + h * 0.1f, cy, cx - h * 0.85f, cy + h * 0.7f)
                c.drawLine(cx + h * 0.45f, cy - h * 0.6f, cx + h * 0.45f, cy + h * 0.6f, stroke)
                c.drawLine(cx + h * 0.85f, cy - h * 0.6f, cx + h * 0.85f, cy + h * 0.6f, stroke)
            }
            "next", "prev" -> {
                val dir = if (b.icon == "next") 1f else -1f
                tri(cx - dir * h * 0.9f, cy - h * 0.6f, cx - dir * h * 0.1f, cy, cx - dir * h * 0.9f, cy + h * 0.6f)
                tri(cx - dir * h * 0.15f, cy - h * 0.6f, cx + dir * h * 0.65f, cy, cx - dir * h * 0.15f, cy + h * 0.6f)
                c.drawLine(cx + dir * h * 0.85f, cy - h * 0.6f, cx + dir * h * 0.85f, cy + h * 0.6f, stroke)
            }
            "stop" -> { r2(cx - h * 0.6f, cy - h * 0.6f, cx + h * 0.6f, cy + h * 0.6f); c.drawRoundRect(tmp, h * 0.12f, h * 0.12f, p) }
            "vol_up", "vol_down", "mute" -> {
                speaker(cx - h * 0.05f)
                val x = cx + h * 0.55f
                when (b.icon) {
                    "vol_up" -> { c.drawLine(x - h * 0.3f, cy, x + h * 0.3f, cy, stroke); c.drawLine(x, cy - h * 0.3f, x, cy + h * 0.3f, stroke) }
                    "vol_down" -> c.drawLine(x - h * 0.3f, cy, x + h * 0.3f, cy, stroke)
                    else -> { c.drawLine(x - h * 0.28f, cy - h * 0.28f, x + h * 0.28f, cy + h * 0.28f, stroke); c.drawLine(x - h * 0.28f, cy + h * 0.28f, x + h * 0.28f, cy - h * 0.28f, stroke) }
                }
            }
            "shot" -> {
                val e = h * 0.85f; val k = h * 0.4f
                for ((sx, sy) in listOf(-1f to -1f, 1f to -1f, -1f to 1f, 1f to 1f)) {
                    c.drawLine(cx + sx * e, cy + sy * e, cx + sx * (e - k), cy + sy * e, stroke)
                    c.drawLine(cx + sx * e, cy + sy * e, cx + sx * e, cy + sy * (e - k), stroke)
                }
                c.drawCircle(cx, cy, h * 0.28f, p)
            }
            "tasks" -> {
                val hs = listOf(0.5f, 1.1f, 0.8f, 1.4f)
                hs.forEachIndexed { i, v ->
                    val x = cx - h * 0.75f + i * h * 0.5f
                    c.drawLine(x, cy + h * 0.7f, x, cy + h * 0.7f - v * h, stroke)
                }
            }
            "desktop" -> {
                r2(cx - h * 0.9f, cy - h * 0.7f, cx + h * 0.9f, cy + h * 0.4f); c.drawRoundRect(tmp, h * 0.1f, h * 0.1f, stroke)
                c.drawLine(cx, cy + h * 0.4f, cx, cy + h * 0.75f, stroke)
                c.drawLine(cx - h * 0.45f, cy + h * 0.8f, cx + h * 0.45f, cy + h * 0.8f, stroke)
            }
            "lock" -> {
                r2(cx - h * 0.4f, cy - h * 0.85f, cx + h * 0.4f, cy + h * 0.1f); c.drawArc(tmp, 180f, 180f, false, stroke)
                c.drawLine(cx - h * 0.4f, cy - h * 0.4f, cx - h * 0.4f, cy - h * 0.05f, stroke)
                c.drawLine(cx + h * 0.4f, cy - h * 0.4f, cx + h * 0.4f, cy - h * 0.05f, stroke)
                r2(cx - h * 0.7f, cy - h * 0.1f, cx + h * 0.7f, cy + h * 0.85f); c.drawRoundRect(tmp, h * 0.15f, h * 0.15f, p)
            }
            "calc" -> {
                r2(cx - h * 0.65f, cy - h * 0.85f, cx + h * 0.65f, cy + h * 0.85f); c.drawRoundRect(tmp, h * 0.15f, h * 0.15f, stroke)
                c.drawLine(cx - h * 0.35f, cy - h * 0.45f, cx + h * 0.35f, cy - h * 0.45f, stroke)
                for (gy in 0..1) for (gx in -1..1) c.drawCircle(cx + gx * h * 0.32f, cy + h * 0.08f + gy * h * 0.38f, h * 0.09f, p)
            }
            "folder" -> {
                path.reset()
                path.moveTo(cx - h * 0.9f, cy - h * 0.55f)
                path.lineTo(cx - h * 0.3f, cy - h * 0.55f)
                path.lineTo(cx - h * 0.15f, cy - h * 0.35f)
                path.lineTo(cx + h * 0.9f, cy - h * 0.35f)
                path.lineTo(cx + h * 0.9f, cy + h * 0.65f)
                path.lineTo(cx - h * 0.9f, cy + h * 0.65f)
                path.close()
                c.drawPath(path, stroke)
            }
            "rgb" -> {
                val rr = h * 0.48f
                for ((col, ang) in listOf(0xFFFF4D5E.toInt() to -90.0, 0xFF3DFC8A.toInt() to 30.0, 0xFF4D8BFF.toInt() to 150.0)) {
                    p.color = (col and 0x00FFFFFF) or 0xC0000000.toInt()
                    val a = Math.toRadians(ang)
                    c.drawCircle(cx + (Math.cos(a) * h * 0.36).toFloat(), cy + (Math.sin(a) * h * 0.36).toFloat(), rr, p)
                }
                p.color = color
            }
            "link" -> {
                c.save(); c.rotate(-40f, cx, cy)
                r2(cx - h * 0.95f, cy - h * 0.3f, cx + h * 0.1f, cy + h * 0.3f); c.drawRoundRect(tmp, h * 0.3f, h * 0.3f, stroke)
                r2(cx - h * 0.1f, cy - h * 0.3f, cx + h * 0.95f, cy + h * 0.3f); c.drawRoundRect(tmp, h * 0.3f, h * 0.3f, stroke)
                c.restore()
            }
            "app" -> for (gy in 0..1) for (gx in 0..1) {
                r2(cx - h * 0.8f + gx * h * 0.9f, cy - h * 0.8f + gy * h * 0.9f, cx - h * 0.1f + gx * h * 0.9f, cy - h * 0.1f + gy * h * 0.9f)
                c.drawRoundRect(tmp, h * 0.15f, h * 0.15f, p)
            }
            "keys" -> {
                r2(cx - h * 0.95f, cy - h * 0.55f, cx + h * 0.95f, cy + h * 0.55f); c.drawRoundRect(tmp, h * 0.15f, h * 0.15f, stroke)
                for (gx in -2..2) c.drawCircle(cx + gx * h * 0.33f, cy - h * 0.15f, h * 0.07f, p)
                c.drawLine(cx - h * 0.45f, cy + h * 0.25f, cx + h * 0.45f, cy + h * 0.25f, stroke)
            }
            "mic" -> {
                r2(cx - h * 0.3f, cy - h * 0.9f, cx + h * 0.3f, cy + h * 0.2f); c.drawRoundRect(tmp, h * 0.3f, h * 0.3f, p)
                r2(cx - h * 0.6f, cy - h * 0.5f, cx + h * 0.6f, cy + h * 0.5f); c.drawArc(tmp, 0f, 180f, false, stroke)
                c.drawLine(cx, cy + h * 0.5f, cx, cy + h * 0.85f, stroke)
            }
            "game" -> {
                r2(cx - h * 0.95f, cy - h * 0.5f, cx + h * 0.95f, cy + h * 0.55f); c.drawRoundRect(tmp, h * 0.5f, h * 0.5f, stroke)
                c.drawLine(cx - h * 0.65f, cy, cx - h * 0.25f, cy, stroke)
                c.drawLine(cx - h * 0.45f, cy - h * 0.2f, cx - h * 0.45f, cy + h * 0.2f, stroke)
                c.drawCircle(cx + h * 0.35f, cy - h * 0.1f, h * 0.1f, p)
                c.drawCircle(cx + h * 0.6f, cy + h * 0.12f, h * 0.1f, p)
            }
            "music" -> {
                c.drawCircle(cx - h * 0.45f, cy + h * 0.55f, h * 0.28f, p)
                c.drawCircle(cx + h * 0.5f, cy + h * 0.4f, h * 0.28f, p)
                c.drawLine(cx - h * 0.2f, cy + h * 0.55f, cx - h * 0.2f, cy - h * 0.7f, stroke)
                c.drawLine(cx + h * 0.75f, cy + h * 0.4f, cx + h * 0.75f, cy - h * 0.85f, stroke)
                c.drawLine(cx - h * 0.2f, cy - h * 0.7f, cx + h * 0.75f, cy - h * 0.85f, stroke)
            }
            "chat" -> {
                c.drawCircle(cx, cy, h * 0.85f, stroke)
                c.drawCircle(cx - h * 0.3f, cy - h * 0.2f, h * 0.1f, p)
                c.drawCircle(cx + h * 0.3f, cy - h * 0.2f, h * 0.1f, p)
                r2(cx - h * 0.45f, cy - h * 0.3f, cx + h * 0.45f, cy + h * 0.45f); c.drawArc(tmp, 20f, 140f, false, stroke)
            }
            else -> {
                text.typeface = bold
                text.textSize = s * 0.8f
                text.color = color
                c.drawText(b.label.trim().take(1).uppercase(), cx, cy + s * 0.28f, text)
            }
        }
    }

    private val tmp = RectF()
    private fun r2(l: Float, t: Float, rr: Float, b: Float) = tmp.set(l, t, rr, b)

    // ---------------------------------------------------------------- touch
    private fun hit(x: Float, y: Float) = cells.indexOfFirst { it.contains(x, y) }

    override fun onTouchEvent(e: MotionEvent): Boolean {
        if (e.actionMasked == MotionEvent.ACTION_DOWN && !editChip.isEmpty && editChip.contains(e.x, e.y)) {
            if (haptics) performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
            onEditToggle?.invoke()
            return false
        }
        if (message != null) return false
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                down = hit(e.x, e.y)
                longFired = false
                if (down >= 0) {
                    if (haptics) performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
                    if (!editing && onLongPress != null) postDelayed(longPress, 650)
                }
                invalidate()
                return down >= 0
            }
            MotionEvent.ACTION_MOVE -> {
                if (down >= 0 && hit(e.x, e.y) != down) { down = -1; removeCallbacks(longPress); invalidate() }
            }
            MotionEvent.ACTION_UP -> {
                removeCallbacks(longPress)
                val i = down
                down = -1
                if (i >= 0 && !longFired && hit(e.x, e.y) == i) {
                    if (editing) onEdit?.invoke(i) else buttons.getOrNull(i)?.let { onPress?.invoke(it) }
                    performClick()
                }
                invalidate()
            }
            MotionEvent.ACTION_CANCEL -> { down = -1; removeCallbacks(longPress); invalidate() }
        }
        return true
    }

    override fun performClick(): Boolean {
        super.performClick()
        return true
    }
}

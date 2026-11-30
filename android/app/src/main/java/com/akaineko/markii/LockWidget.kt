package com.akaineko.markii

import android.app.AlarmManager
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.text.style.RelativeSizeSpan
import android.widget.RemoteViews

/**
 * Mark II widget for the lock screen (Android 4.2-4.4 keyguard widgets) and the
 * home screen: the PC's CPU, GPU, RAM and network, in the app's theme. Tapping
 * it opens the Deck. It refreshes itself every 30 s with a non-waking alarm, so
 * it only uses the network while the screen is on.
 */
class LockWidget : AppWidgetProvider() {
    companion object {
        private const val ACTION_TICK = "com.akaineko.markii.WIDGET_TICK"
        private const val EVERY_MS = 30_000L

        /** Redraws the widget now (theme changed, paired again...). */
        fun refresh(ctx: Context) {
            ctx.sendBroadcast(Intent(ctx, LockWidget::class.java).setAction(ACTION_TICK))
        }

        private fun tickIntent(ctx: Context) =
            PendingIntent.getBroadcast(ctx, 1, Intent(ctx, LockWidget::class.java).setAction(ACTION_TICK), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
    }

    override fun onUpdate(ctx: Context, mgr: AppWidgetManager, ids: IntArray) = tick(ctx)

    override fun onReceive(ctx: Context, intent: Intent) {
        super.onReceive(ctx, intent)
        if (intent.action == ACTION_TICK) tick(ctx)
    }

    override fun onDisabled(ctx: Context) {
        (ctx.getSystemService(Context.ALARM_SERVICE) as AlarmManager).cancel(tickIntent(ctx))
    }

    private fun tick(ctx: Context) {
        val app = ctx.applicationContext
        val mgr = AppWidgetManager.getInstance(app)
        val ids = mgr.getAppWidgetIds(ComponentName(app, LockWidget::class.java))
        if (ids.isEmpty()) return
        val pending = goAsync()
        Thread {
            try {
                val prefs = app.getSharedPreferences("markii", Context.MODE_PRIVATE)
                val address = prefs.getString("address", "") ?: ""
                val token = prefs.getString("token", "") ?: ""
                val solo = prefs.getBoolean("solo", false)
                val r = if (solo || token.isEmpty()) null else runCatching { Api.snapshot(address, token) }
                val status = when {
                    solo -> "modo sem PC"
                    token.isEmpty() -> "abra o Mark II para parear"
                    r?.isSuccess == true -> r.getOrNull()?.host?.ifBlank { null }?.let { "$it · toque para abrir o deck" } ?: "toque para abrir o deck"
                    else -> "sem conexão com o PC"
                }
                mgr.updateAppWidget(ids, views(app, r?.getOrNull(), status))
            } finally {
                // non-waking: while the screen is off it waits for the next wake-up
                val at = System.currentTimeMillis() + EVERY_MS
                (app.getSystemService(Context.ALARM_SERVICE) as AlarmManager).setExact(AlarmManager.RTC, at, tickIntent(app))
                pending.finish()
            }
        }.start()
    }

    private fun views(ctx: Context, s: Snap?, status: String): RemoteViews {
        val pal = Themes.current(ctx)
        val v = RemoteViews(ctx.packageName, R.layout.lock_widget)
        v.setInt(R.id.w_root, "setBackgroundColor", (pal.bg and 0x00FFFFFF) or (0xCC shl 24))
        v.setTextColor(R.id.w_title, pal.amber)
        v.setTextColor(R.id.w_status, pal.muted)
        v.setTextViewText(R.id.w_status, status)
        fun num(id: Int, label: String, value: String, color: Int) {
            val b = SpannableStringBuilder(label)
            b.setSpan(RelativeSizeSpan(0.6f), 0, label.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            b.setSpan(ForegroundColorSpan(pal.muted), 0, label.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            b.append('\n')
            val start = b.length
            b.append(value)
            b.setSpan(ForegroundColorSpan(color), start, b.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            v.setTextViewText(id, b)
        }
        if (s == null) {
            for ((id, l) in listOf(R.id.w_cpu to "CPU", R.id.w_gpu to "GPU", R.id.w_ram to "RAM", R.id.w_net to "REDE")) num(id, l, "—", pal.muted)
        } else {
            num(R.id.w_cpu, "CPU", "%.0f%%".format(s.cpuLoad) + (s.cpuTemp?.let { " %.0f°".format(it) } ?: ""), pal.tempCol(s.cpuTemp))
            num(R.id.w_gpu, "GPU", (s.gpuLoad?.let { "%.0f%%".format(it) } ?: "—") + (s.gpuTemp?.let { " %.0f°".format(it) } ?: ""), pal.tempCol(s.gpuTemp))
            num(R.id.w_ram, "RAM", "%.0f%%".format(s.ramPct), if (s.ramPct >= 90) pal.red else pal.text)
            num(R.id.w_net, "REDE ↓", PanelView.rate(s.netRx), pal.cyan)
            if (s.alerts.isNotEmpty()) {
                v.setTextViewText(R.id.w_status, "⚠ " + s.alerts.first())
                v.setTextColor(R.id.w_status, pal.red)
            }
        }
        val open = Intent(ctx, MainActivity::class.java)
            .putExtra(MainActivity.EXTRA_TAB, 4)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        v.setOnClickPendingIntent(R.id.w_root, PendingIntent.getActivity(ctx, 2, open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE))
        return v
    }
}

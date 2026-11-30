package com.akaineko.markii

import android.app.Activity
import android.app.AlertDialog
import android.content.res.ColorStateList
import android.content.Context
import android.graphics.Typeface
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.InputType
import android.view.Gravity
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import org.json.JSONObject
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Pair once with the address and PIN shown in Mark II (Configurações > Celular e óculos),
 * then show the live panel. The only thing the app can ask of the PC is "press button
 * <id>" on the Deck tab, and only when the PC turned the deck on; what a button does
 * is defined on the PC.
 */
class MainActivity : Activity() {
    private val prefs by lazy { getSharedPreferences("markii", Context.MODE_PRIVATE) }
    private val io = Executors.newSingleThreadExecutor()
    /** Deck presses go out at once, never behind the 1 s refresh loop. */
    private val pressIo = Executors.newSingleThreadExecutor()
    /** Extra monitor touches, in order, never behind presses or the refresh loop. */
    private val inputIo = Executors.newSingleThreadExecutor()
    private val inputPending = java.util.concurrent.atomic.AtomicInteger(0)
    /** Bumped to end the running screen stream. */
    private val streamGen = java.util.concurrent.atomic.AtomicInteger(0)
    @Volatile private var streamConn: java.net.HttpURLConnection? = null
    private var monitor: MonitorView? = null
    private var navBar: LinearLayout? = null
    private val ui = Handler(Looper.getMainLooper())
    private val polling = AtomicBoolean(false)
    private var panel: PanelView? = null
    private var pal: Palette = Themes.fixed[0]

    private val address get() = prefs.getString("address", "") ?: ""
    private val token get() = prefs.getString("token", "") ?: ""
    private val shareDevice get() = prefs.getBoolean("share_device", true)
    /** "Sem PC": only this phone / headset's own status; the app opens no network connection. */
    private val solo get() = prefs.getBoolean("solo", false)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        pal = Themes.current(this)
        paintWindow()
        applyOverLock()
        openTabFrom(intent)
        if (token.isEmpty() && !solo) showConnect(null) else showPanel()
    }

    override fun onResume() {
        super.onResume()
        // Material You follows the wallpaper: pick up a change made while we were away
        val fresh = Themes.current(this)
        if (fresh.bg != pal.bg || fresh.amber != pal.amber) applyTheme(fresh)
        if (panel != null) startPolling()
        if (panel != null && tab == 5) startStream()
    }

    override fun onPause() {
        super.onPause()
        polling.set(false)
        stopStream()
        // the benchmark and the stress test never keep going with the app out of sight
        Bench.stop()
        Stress.stop()
    }

    @Deprecated("Activity API")
    override fun onBackPressed() {
        // the monitor fills the screen: Back returns to the tabs
        if (panel != null && tab == 5) selectTab(4) else @Suppress("DEPRECATION") super.onBackPressed()
    }

    private fun dp(v: Int) = (v * resources.displayMetrics.density).toInt()

    private fun paintWindow() {
        Compat.bars(window, pal.bg)
        window.decorView.setBackgroundColor(pal.bg)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) applyDeckWindow()
    }

    /** On the Deck tab: screen stays on and, if chosen, the system bars hide (swipe to show). */
    @Suppress("DEPRECATION")
    private fun applyDeckWindow() {
        val onMonitor = panel != null && tab == 5
        val onDeck = panel != null && tab == 4
        if (onMonitor || (onDeck && prefs.getBoolean("deck_awake", true))) window.addFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        else window.clearFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        val full = onMonitor || (onDeck && prefs.getBoolean("deck_full", true))
        window.decorView.systemUiVisibility = if (full) {
            android.view.View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY or android.view.View.SYSTEM_UI_FLAG_FULLSCREEN or
                android.view.View.SYSTEM_UI_FLAG_HIDE_NAVIGATION or android.view.View.SYSTEM_UI_FLAG_LAYOUT_STABLE
        } else 0
    }

    private fun applyTheme(p: Palette) {
        pal = p
        paintWindow()
        LockWidget.refresh(this)
        val pv = panel
        if (pv != null) showPanel(pv.snap) else showConnect(null)
    }

    /** Accent button with readable text on any theme. */
    private fun accentButton(t: String, primary: Boolean) = Button(this).apply {
        text = t
        isAllCaps = false
        Compat.tintButton(this, if (primary) pal.amber else pal.panel2, resources.displayMetrics.density)
        setTextColor(if (primary) (if (pal.light) 0xFFFFFFFF.toInt() else pal.bg) else pal.text)
    }

    private fun pickTheme() {
        val choices = Themes.choices()
        val current = Themes.selectedKey(this)
        val idx = choices.indexOfFirst { it.first == current }.coerceAtLeast(0)
        AlertDialog.Builder(this, Compat.dialogTheme(pal.light))
            .setTitle("Tema")
            .setSingleChoiceItems(choices.map { it.second }.toTypedArray(), idx) { d, which ->
                Themes.select(this, choices[which].first)
                d.dismiss()
                applyTheme(Themes.current(this))
            }
            .setNegativeButton("Fechar", null)
            .show()
    }

    private fun showConnect(message: String?) {
        polling.set(false)
        panel = null
        val col = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(dp(32), dp(28), dp(32), dp(28))
            setBackgroundColor(pal.bg)
        }
        fun label(t: String, size: Float, color: Int, bold: Boolean = false) = TextView(this).apply {
            text = t
            textSize = size
            setTextColor(color)
            if (bold) typeface = Typeface.DEFAULT_BOLD
        }
        col.addView(label("MARK II", 28f, pal.amber, true))
        col.addView(label("No PC, abra o Mark II > Configurações > Celular e óculos, ligue a opção e use o endereço e o PIN mostrados.", 15f, pal.muted).apply {
            setPadding(0, dp(8), 0, dp(16))
            gravity = Gravity.CENTER
        })
        val addr = EditText(this).apply {
            hint = "endereço (ex.: 192.168.0.10:47820)"
            setText(address)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
            setTextColor(pal.text)
            setHintTextColor(pal.muted)
            isSingleLine = true
        }
        val pin = EditText(this).apply {
            hint = "PIN (6 dígitos)"
            inputType = InputType.TYPE_CLASS_NUMBER
            setTextColor(pal.text)
            setHintTextColor(pal.muted)
            isSingleLine = true
        }
        val status = label(message ?: "", 15f, if (message == null) pal.muted else pal.red).apply {
            setPadding(0, dp(12), 0, 0)
            gravity = Gravity.CENTER
        }
        for (e in listOf(addr, pin)) Compat.tintEdit(e, pal.amber)
        val go = accentButton("Conectar", true).apply {
            setOnClickListener {
                val a = addr.text.toString().trim()
                val p = pin.text.toString().trim()
                if (a.isEmpty() || p.length != 6) {
                    status.setTextColor(pal.red)
                    status.text = "Digite o endereço e os 6 dígitos do PIN."
                    return@setOnClickListener
                }
                isEnabled = false
                status.setTextColor(pal.muted)
                status.text = "conectando…"
                io.execute {
                    val r = runCatching { Api.pair(a, p, DeviceInfo.name()) }
                    ui.post {
                        isEnabled = true
                        r.onSuccess { t ->
                            prefs.edit().putString("address", a).putString("token", t).putBoolean("solo", false).apply()
                            tab = 0
                            showPanel()
                        }.onFailure { e ->
                            status.setTextColor(pal.red)
                            status.text = when (e) {
                                is Api.HttpError -> e.message
                                else -> "Não achei o Mark II nesse endereço. Ele está aberto, com a opção ligada, na mesma rede?"
                            }
                        }
                    }
                }
            }
        }
        val alone = accentButton("Usar sem PC", false).apply {
            setOnClickListener {
                prefs.edit().putBoolean("solo", true).apply()
                tab = 2
                showPanel()
            }
        }
        col.addView(addr, LinearLayout.LayoutParams(dp(420), WRAP_CONTENT))
        col.addView(pin, LinearLayout.LayoutParams(dp(420), WRAP_CONTENT))
        col.addView(go, LinearLayout.LayoutParams(dp(200), WRAP_CONTENT).apply { topMargin = dp(12) })
        col.addView(status)
        col.addView(alone, LinearLayout.LayoutParams(dp(200), WRAP_CONTENT).apply { topMargin = dp(8) })
        col.addView(label("Sem PC, o app mostra só a bateria, o aquecimento, a memória e o Wi-Fi deste aparelho, sem usar a rede.", 13f, pal.dim).apply {
            setPadding(0, dp(4), 0, 0)
            gravity = Gravity.CENTER
        })
        col.addView(android.widget.CheckBox(this).apply {
            text = "Mostrar a bateria e o status deste aparelho no Mark II do PC"
            setTextColor(pal.muted)
            Compat.tintCheck(this, pal.amber)
            isChecked = shareDevice
            setOnCheckedChangeListener { _, v -> prefs.edit().putBoolean("share_device", v).apply() }
        }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { topMargin = dp(16) })
        col.addView(accentButton("Tema", false).apply { setOnClickListener { pickTheme() } },
            LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { topMargin = dp(20) })
        setContentView(col)
    }


    // ---------------------------------------------------------------- tabs
    /** Last tab used (a tablet left on the Deck opens on the Deck). */
    private var tab: Int
        get() = prefs.getInt("tab", 0)
        set(v) { prefs.edit().putInt("tab", v).apply() }
    private var last: Snap? = null
    private var deck: DeckView? = null
    private var deckData: Api.Deck? = null
    private var deckMsg: String? = "carregando os botões…"
    /** Whole deck.json while editing (actions included); null outside edit mode. */
    private var deckFull: JSONObject? = null
    private var editing = false
    private val hist = ArrayDeque<Double>()
    private var content: FrameLayout? = null
    private var listBox: LinearLayout? = null
    private var navItems = listOf<TextView>()
    /** Tab ids shown in the bar (0 Painel, 4 Deck, 5 Monitor, 1 Detalhes, 2 Este aparelho, 6 Benchmark, 3 Ajustes). */
    private var navIds = listOf(0, 4, 1, 2, 3)
    private var deviceLine = ""
    private var liveStatus = "conectando…"
    private var lastDevice: JSONObject? = null

    private fun showPanel(keep: Snap? = null) {
        if (keep != null) last = keep
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(pal.bg)
        }
        val body = FrameLayout(this)
        root.addView(body, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
        val nav = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setBackgroundColor(pal.panel)
            setPadding(0, dp(6), 0, dp(8))
        }
        val names = listOf("◉" to "Painel", "▤" to "Detalhes", "▯" to "Este aparelho", "⚙" to "Ajustes", "▦" to "Deck", "▭" to "Monitor", "⏱" to "Benchmark")
        navIds = if (solo) listOf(2, 6, 3) else listOf(0, 4, 5, 1, 2, 6, 3)
        navBar = nav
        if (tab !in navIds) tab = navIds.first()
        navItems = navIds.map { i ->
            val (icon, name) = names[i]
            TextView(this).apply {
                text = "$icon\n$name"
                gravity = Gravity.CENTER
                textSize = 12f
                setPadding(0, dp(4), 0, dp(4))
                setOnClickListener { selectTab(i) }
            }.also { nav.addView(it, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f)) }
        }
        root.addView(nav, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        content = body
        panel = PanelView(this)
        deck = null
        setContentView(root)
        selectTab(tab)
        startPolling()
    }

    private fun selectTab(i: Int) {
        if (i != 4) { editing = false; deckFull = null }
        if (i != 5) { stopStream(); monitor = null }
        if (i != 6) { Bench.stop(); Stress.stop() }
        tab = i
        navItems.forEachIndexed { j, t -> t.setTextColor(if (navIds.getOrNull(j) == i) pal.amber else pal.muted) }
        // the monitor uses the whole screen (Back brings the tabs back)
        navBar?.visibility = if (i == 5) android.view.View.GONE else android.view.View.VISIBLE
        val body = content ?: return
        body.removeAllViews()
        listBox = null
        if (i == 5) {
            val mv = MonitorView(this).also { monitor = it }
            mv.pal = pal
            mv.onInput = { t, x, y, w -> sendInput(t, x, y, w) }
            body.addView(mv, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
            startStream()
        } else if (i == 0) {
            val pv = panel ?: PanelView(this).also { panel = it }
            pv.pal = pal
            pv.cpuHist = hist.toList()
            pv.device = deviceLine
            pv.status = liveStatus
            pv.snap = last
            body.addView(pv, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
        } else if (i == 4) {
            val dv = deck ?: DeckView(this).also { deck = it }
            dv.onPress = { b -> press(b) }
            dv.onEdit = { idx -> editButton(idx) }
            dv.onLongPress = { idx -> startEdit(idx) }
            dv.onEditToggle = { if (editing) { editing = false; deckFull = null; fillDeck() } else startEdit(null) }
            fillDeck()
            body.addView(dv, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))        } else {
            val sv = ScrollView(this)
            val box = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(18), dp(14), dp(18), dp(18))
            }
            sv.addView(box)
            body.addView(sv, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
            listBox = box
            fillList()
        }
        applyDeckWindow()
    }

    private fun fillDeck() {
        val dv = deck ?: return
        dv.pal = pal
        dv.snap = last
        dv.status = liveStatus
        val d = deckData
        val cols = prefs.getInt("deck_cols", 0)
        dv.columns = if (cols > 0) cols else d?.columns ?: 5
        dv.showHeader = prefs.getBoolean("deck_header", true)
        dv.showLabels = prefs.getBoolean("deck_labels", true)
        dv.useColors = prefs.getBoolean("deck_colors", true)
        dv.haptics = prefs.getBoolean("deck_haptics", true)
        dv.shape = prefs.getInt("deck_shape", 0)
        dv.textScale = prefs.getFloat("deck_text", 1f)
        dv.showEditChip = d?.enabled == true
        dv.editing = editing
        dv.buttons = d?.buttons ?: emptyList()
        dv.message = if (editing) null else deckMsg
    }

    private val editOffMsg =
        "Para editar os botões por aqui, ligue no PC:\nMark II → Configurações → Celular e óculos → \"Permitir editar os botões pelo app\" → Salvar.\n\nSem isso, o deck só pode ser editado no PC (botão \"Editar botões\")."

    /** Enters edit mode (reads the whole deck.json from the PC); opens a button's editor if given. */
    private fun startEdit(open: Int?) {
        val (a, t) = address to token
        pressIo.execute {
            val r = runCatching { Api.deckFull(a, t) }
            ui.post {
                r.onSuccess { full ->
                    deckFull = full
                    editing = true
                    deckData = Api.publicOf(full)
                    deckMsg = null
                    fillDeck()
                    if (open != null) editButton(open)
                }
                r.onFailure { e ->
                    val msg = if (e is Api.HttpError && (e.code == 403 || e.code == 404)) editOffMsg else "Não consegui falar com o PC: ${e.message}"
                    AlertDialog.Builder(this, Compat.dialogTheme(pal.light)).setTitle("Editar botões").setMessage(msg).setPositiveButton("Ok", null).show()
                }
            }
        }
    }

    private fun editButton(idx: Int) {
        val full = deckFull ?: return startEdit(idx)
        DeckEditor(this, pal, full, idx) { deck, done ->
            val (a, t) = address to token
            pressIo.execute {
                val r = runCatching { Api.saveDeck(a, t, deck) }
                ui.post {
                    r.onSuccess { saved ->
                        deckFull = saved
                        deckData = Api.publicOf(saved)
                        fillDeck()
                        done(null)
                    }
                    r.onFailure { e ->
                        done(if (e is Api.HttpError && e.code == 403) editOffMsg else e.message ?: "erro ao salvar")
                    }
                }
            }
        }.show()
    }

    private fun press(b: DeckButton) {
        val (a, t) = address to token
        pressIo.execute {
            val r = runCatching { Api.press(a, t, b.id) }
            ui.post {
                deck?.result(b.id, r.isSuccess)
                val e = r.exceptionOrNull()
                if (e is Api.HttpError && e.code == 403) {
                    deckMsg = "Os botões estão desligados no PC.\nNo Mark II: Configurações → Celular e óculos → Permitir botões (stream deck) → Salvar."
                    fillDeck()
                }
            }
        }
    }

    // ---------------------------------------------------------------- extra monitor
    private val monitorOffMsg = "O monitor extra está desligado no PC.\nNo Mark II: Configurações → Celular e óculos →\n\"Permitir monitor extra\" → Salvar."

    /** Reads frames from the PC until stopped; reconnects by itself. */
    private fun startStream() {
        val gen = streamGen.incrementAndGet()
        val (a, t) = address to token
        Thread {
            val opts = android.graphics.BitmapFactory.Options().apply {
                inMutable = true
                inPreferredConfig = android.graphics.Bitmap.Config.RGB_565
            }
            // two bitmaps in turn: one on screen, the other being decoded
            val pool = arrayOfNulls<android.graphics.Bitmap>(2)
            var k = 0
            var buf = ByteArray(256 * 1024)
            while (streamGen.get() == gen) {
                var conn: java.net.HttpURLConnection? = null
                try {
                    conn = Api.openScreen(a, t)
                    streamConn = conn
                    val inp = java.io.DataInputStream(java.io.BufferedInputStream(conn.inputStream, 64 * 1024))
                    while (streamGen.get() == gen) {
                        val n = inp.readInt()
                        if (n <= 0 || n > 8_000_000) break
                        if (buf.size < n) buf = ByteArray(n + n / 4)
                        inp.readFully(buf, 0, n)
                        opts.inBitmap = pool[k]
                        val bmp = try {
                            android.graphics.BitmapFactory.decodeByteArray(buf, 0, n, opts)
                        } catch (_e: IllegalArgumentException) {
                            // size changed on the PC: start over without reusing
                            opts.inBitmap = null
                            pool[0] = null; pool[1] = null
                            android.graphics.BitmapFactory.decodeByteArray(buf, 0, n, opts)
                        } ?: continue
                        pool[k] = bmp
                        k = 1 - k
                        ui.post { if (streamGen.get() == gen) monitor?.show(bmp) }
                    }
                } catch (e: Api.HttpError) {
                    val msg = when (e.code) {
                        403 -> monitorOffMsg
                        404 -> "Sem tela virtual no PC: ${e.message}"
                        401 -> "O PC removeu este aparelho. Pareie de novo com o PIN."
                        else -> "O PC recusou: ${e.message}"
                    }
                    ui.post { if (streamGen.get() == gen) { monitor?.clear(); monitor?.message = msg } }
                    runCatching { Thread.sleep(3000) }
                } catch (_e: Exception) {
                    if (streamGen.get() != gen) break
                    ui.post { if (streamGen.get() == gen) { monitor?.clear(); monitor?.message = "Sem conexão com o PC…\ntentando de novo (o Mark II está aberto?)" } }
                    runCatching { Thread.sleep(2000) }
                } finally {
                    if (streamConn === conn) streamConn = null
                    conn?.disconnect()
                }
            }
        }.start()
    }

    private fun stopStream() {
        streamGen.incrementAndGet()
        val c = streamConn ?: return
        streamConn = null
        inputIo.execute { runCatching { c.disconnect() } }
    }

    private fun sendInput(type: String, x: Float, y: Float, wheel: Float) {
        // moves pile up on a slow network: drop them, never clicks or releases
        if (type == "move" && inputPending.get() > 2) return
        inputPending.incrementAndGet()
        val (a, t) = address to token
        inputIo.execute {
            runCatching { Api.input(a, t, type, x, y, wheel) }
            inputPending.decrementAndGet()
        }
    }

    /** Turns the "home screen" entry of the manifest on or off (only this app's own component). */
    private fun setHome(on: Boolean) {
        val cn = android.content.ComponentName(this, "$packageName.Home")
        packageManager.setComponentEnabledSetting(
            cn,
            if (on) android.content.pm.PackageManager.COMPONENT_ENABLED_STATE_ENABLED else android.content.pm.PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
            android.content.pm.PackageManager.DONT_KILL_APP,
        )
        if (on) startActivity(android.content.Intent(android.content.Intent.ACTION_MAIN).addCategory(android.content.Intent.CATEGORY_HOME).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    // ---- list building blocks
    private fun section(box: LinearLayout, title: String) {
        box.addView(TextView(this).apply {
            text = title.uppercase()
            textSize = 12f
            Compat.spacing(this, 0.08f)
            setTextColor(pal.amber)
            typeface = Typeface.DEFAULT_BOLD
            setPadding(0, dp(18), 0, dp(6))
        })
    }

    private fun kv(box: LinearLayout, k: String, v: String, color: Int = pal.text) {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(5), 0, dp(5))
        }
        row.addView(TextView(this).apply { text = k; textSize = 15f; setTextColor(pal.muted) }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        row.addView(TextView(this).apply { text = v; textSize = 15f; setTextColor(color); gravity = Gravity.END })
        box.addView(row)
    }

    private fun barRow(box: LinearLayout, k: String, pct: Double, color: Int, right: String) {
        kv(box, k, right)
        box.addView(BarView(this, pct, color, pal.line), LinearLayout.LayoutParams(MATCH_PARENT, dp(8)).apply { bottomMargin = dp(4) })
    }

    private fun note(box: LinearLayout, t: String, color: Int = pal.muted) {
        box.addView(TextView(this).apply { text = t; textSize = 14f; setTextColor(color); setPadding(0, dp(6), 0, dp(6)) })
    }

    /** A "name: value" row that opens a list to pick from. */
    private fun choice(box: LinearLayout, k: String, options: List<String>, current: Int, pick: (Int) -> Unit) {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(10), 0, dp(10))
            isClickable = true
        }
        row.addView(TextView(this).apply { text = k; textSize = 15f; setTextColor(pal.muted) }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        row.addView(TextView(this).apply { text = "${options.getOrElse(current) { options[0] }}  ▾"; textSize = 15f; setTextColor(pal.amber) })
        row.setOnClickListener {
            AlertDialog.Builder(this, Compat.dialogTheme(pal.light))
                .setTitle(k)
                .setSingleChoiceItems(options.toTypedArray(), current) { dlg, which ->
                    dlg.dismiss()
                    pick(which)
                    fillList()
                }
                .setNegativeButton("Fechar", null)
                .show()
        }
        box.addView(row)
    }

    private fun lockSection(box: LinearLayout) {
        section(box, "Tela de bloqueio")
        box.addView(android.widget.CheckBox(this).apply {
            text = "Abrir o Mark II por cima da tela de bloqueio (sem desbloquear)"
            setTextColor(pal.text)
            Compat.tintCheck(this, pal.amber)
            isChecked = prefs.getBoolean("over_lock", false)
            setOnCheckedChangeListener { _, v -> prefs.edit().putBoolean("over_lock", v).apply(); applyOverLock() }
        })
        note(box, "Com o app aberto, ligar a tela mostra o deck direto. Os botões funcionam sem desbloquear: deixe desmarcado se outras pessoas usam o tablet.", pal.dim)
        if (android.os.Build.VERSION.SDK_INT < 21) {
            note(box, "Widget do Mark II (números do PC, toque abre o deck): na tela de bloqueio, deslize para a direita até o \"+\" e escolha Mark II. Se o \"+\" não aparecer, ligue em Configurações → Segurança → Ativar widgets.")
        } else {
            note(box, "Widget do Mark II (números do PC, toque abre o deck): segure o dedo na tela inicial → Widgets → Mark II.")
        }
    }

    // ---- camera lock (device admin "disable-camera" policy: Android's own switch, no root)
    private val dpm get() = getSystemService(Context.DEVICE_POLICY_SERVICE) as android.app.admin.DevicePolicyManager
    private val admin get() = android.content.ComponentName(this, CameraAdmin::class.java)
    private val cameraOff get() = runCatching { dpm.isAdminActive(admin) && dpm.getCameraDisabled(admin) }.getOrDefault(false)

    private fun cameraCheck(box: LinearLayout) {
        section(box, "Câmera")
        box.addView(android.widget.CheckBox(this).apply {
            text = "Bloquear a câmera deste aparelho (para todos os apps)"
            setTextColor(pal.text)
            Compat.tintCheck(this, pal.amber)
            isChecked = cameraOff
            setOnCheckedChangeListener { _, on -> setCamera(on) }
        })
        note(box, "Usa o bloqueio de câmera do próprio Android: o Mark II vira \"administrador do dispositivo\" só para isso (o Android pede para ativar). Desmarcar libera a câmera e tira essa permissão.", pal.dim)
    }

    private fun setCamera(off: Boolean) {
        if (off) {
            if (dpm.isAdminActive(admin)) {
                dpm.setCameraDisabled(admin, true)
                fillList()
            } else {
                startActivityForResult(
                    android.content.Intent(android.app.admin.DevicePolicyManager.ACTION_ADD_DEVICE_ADMIN)
                        .putExtra(android.app.admin.DevicePolicyManager.EXTRA_DEVICE_ADMIN, admin)
                        .putExtra(android.app.admin.DevicePolicyManager.EXTRA_ADD_EXPLANATION, "O Mark II usa isto só para bloquear a câmera, como você pediu em Ajustes."),
                    REQ_ADMIN,
                )
            }
        } else if (dpm.isAdminActive(admin)) {
            dpm.setCameraDisabled(admin, false)
            dpm.removeActiveAdmin(admin)
            fillList()
        }
    }

    @Deprecated("Activity API")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: android.content.Intent?) {
        @Suppress("DEPRECATION")
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQ_ADMIN) {
            if (resultCode == RESULT_OK && dpm.isAdminActive(admin)) dpm.setCameraDisabled(admin, true)
            fillList()
        }
    }

    companion object {
        private const val REQ_ADMIN = 7
        /** Intent extra: tab to open (the lock screen widget opens the Deck). */
        const val EXTRA_TAB = "open_tab"
    }

    override fun onNewIntent(intent: android.content.Intent) {
        super.onNewIntent(intent)
        openTabFrom(intent)
    }

    private fun openTabFrom(intent: android.content.Intent?) {
        val t = intent?.getIntExtra(EXTRA_TAB, -1) ?: -1
        if (t < 0) return
        intent?.removeExtra(EXTRA_TAB)
        tab = t
        if (panel != null) selectTab(t)
    }

    /** "Abrir por cima da tela de bloqueio": the app shows without unlocking first. */
    @Suppress("DEPRECATION")
    private fun applyOverLock() {
        val f = android.view.WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED
        if (prefs.getBoolean("over_lock", false)) window.addFlags(f) else window.clearFlags(f)
    }

    private fun fillList() {
        val box = listBox ?: return
        box.removeAllViews()
        when (tab) {
            1 -> details(box)
            2 -> thisDevice(box)
            3 -> settings(box)
            6 -> benchmark(box)
        }
    }

    private fun stressScreen(box: LinearLayout) {
        section(box, "Teste de stress deste aparelho")
        note(box, "⚠ Experimental por enquanto: os resultados e os limites de temperatura ainda estão sendo ajustados. Acompanhe o teste e pare se algo parecer errado.", pal.orange)
        note(box, "Deixa a peça escolhida a 100% para ver aquecimento, consumo da bateria e estabilidade. Cada teste tem 20 s de repouso antes e depois. Para sozinho se a bateria chegar a 46 °C ou o sistema avisar aquecimento sério. Todas as leituras de cada segundo vão para um arquivo CSV em Downloads/Mark II. Só roda com esta aba aberta.")
        fun fmt(v: Double) = if (kotlin.math.abs(v) >= 100) "%.0f".format(v) else if (kotlin.math.abs(v) >= 10) "%.1f".format(v) else "%.2f".format(v)
        if (!Stress.running) {
            val picks = Stress.targets.indices.map { prefs.getBoolean("stress_pick_$it", it == 0) }
            Stress.targets.forEachIndexed { i, t ->
                box.addView(android.widget.CheckBox(this).apply {
                    text = t
                    textSize = 15f
                    setTextColor(pal.text)
                    isChecked = picks[i]
                    setOnCheckedChangeListener { _, on -> prefs.edit().putBoolean("stress_pick_$i", on).apply() }
                })
            }
            val together = prefs.getBoolean("stress_together", false)
            choice(box, "Como", listOf("Um de cada vez", "Todos juntos"), if (together) 1 else 0) {
                prefs.edit().putBoolean("stress_together", it == 1).apply(); fillList()
            }
            val mins = listOf(1, 5, 10, 15, 30)
            val m = prefs.getInt("stress_minutes", 5)
            choice(box, if (together) "Duração" else "Duração de cada", mins.map { "$it min" }, mins.indexOf(m).coerceAtLeast(0)) {
                prefs.edit().putInt("stress_minutes", mins[it]).apply(); fillList()
            }
            box.addView(accentButton("▶  Iniciar stress", true).apply {
                setOnClickListener {
                    val chosen = Stress.targets.indices.filter { prefs.getBoolean("stress_pick_$it", it == 0) }
                    if (chosen.isEmpty() || Bench.running) return@setOnClickListener
                    val tg = prefs.getBoolean("stress_together", false)
                    Stress.start(this@MainActivity, Stress.plan(chosen, tg, prefs.getInt("stress_minutes", 5) * 60)) { benchChanged() }
                    fillList()
                }
            }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { topMargin = dp(8) })
        } else {
            box.addView(accentButton("■  Parar", false).apply {
                setOnClickListener { Stress.stop(); fillList() }
            }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { topMargin = dp(6) })
            val ph = Stress.phases.getOrNull(Stress.phase)
            if (ph != null) {
                val left = Stress.phases.drop(Stress.phase).sumOf { it.secs } - Stress.phaseSecs
                barRow(box, ph.name, Stress.phaseSecs * 100 / ph.secs, if (ph.targets.isEmpty()) pal.cyan else pal.orange,
                    "falta %d:%02d".format(left.toInt() / 60, left.toInt() % 60))
            }
            note(box, Stress.phases.mapIndexed { i, p -> (if (i == Stress.phase) "▶ " else "") + p.name }.joinToString("  →  "), pal.dim)
            section(box, "Agora")
            Stress.live.forEach { (k, v) -> kv(box, k, fmt(v), if (k.contains("°C")) pal.tempCol(v) else pal.text) }
            if (Stress.live.isEmpty()) note(box, "lendo os sensores…")
        }
        if (Stress.memMb > 0) note(box, "Memória: ${Stress.memMb} MB testados · " + if (Stress.memErrors == 0L) "nenhum erro" else "⚠ ${Stress.memErrors} erros", if (Stress.memErrors == 0L) pal.green else pal.red)
        if (Stress.gpuName.isNotEmpty()) note(box, "GPU: ${Stress.gpuName}")
        Stress.gpuError?.let { note(box, "⚠ GPU: $it", pal.orange) }
        if (Stress.storageMbs > 0) note(box, "Armazenamento: %.0f MB/s (escrita + leitura)".format(Stress.storageMbs))
        Stress.storageError?.let { note(box, "⚠ $it", pal.orange) }
        if (!Stress.running) Stress.ended?.let { note(box, "Terminou antes: $it", if (it.contains("°C") || it.contains("térmico")) pal.red else pal.muted) }
        if (!Stress.running && Stress.stats.any { it.isNotEmpty() }) {
            val key = listOf("Bateria temperatura (°C)", "Consumo da bateria (W)", "Bateria corrente (A)", "Bateria tensão (V)", "GPU temperatura (°C)", "GPU clock (MHz)", "Estado térmico (0 normal … 6 desligando)")
            Stress.phases.forEachIndexed { i, ph ->
                val m = Stress.stats.getOrNull(i) ?: return@forEachIndexed
                if (m.isEmpty()) return@forEachIndexed
                section(box, ph.name)
                // the hottest sensor of the phase, then the key readings
                m.filterKeys { it.startsWith("Sensor ") }.maxByOrNull { it.value.max }?.let { (k, s) ->
                    kv(box, k + " (máx.)", fmt(s.max), pal.tempCol(s.max))
                }
                key.forEach { k -> m[k]?.let { s -> kv(box, k.substringBefore(" (0"), "${fmt(s.min)} / ${fmt(s.avg)} / ${fmt(s.max)}", pal.muted) } }
            }
            note(box, "mín / média / máx · o arquivo tem todas as leituras", pal.dim)
        }
        Stress.saved?.takeIf { !Stress.running }?.let { path ->
            note(box, "Arquivo: $path", pal.text)
            val uri = Stress.savedUri
            if (uri != null) box.addView(accentButton("Compartilhar o arquivo", false).apply {
                setOnClickListener {
                    val send = android.content.Intent(android.content.Intent.ACTION_SEND).setType("text/csv")
                        .putExtra(android.content.Intent.EXTRA_STREAM, uri)
                        .addFlags(android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    try { startActivity(android.content.Intent.createChooser(send, "Enviar registros do stress")) } catch (_: Exception) {}
                }
            }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { topMargin = dp(6) })
        }
    }

    /** Coalesces the benchmark's progress into at most one redraw at a time. */
    private val benchRedraw = AtomicBoolean(false)

    private fun benchChanged() {
        if (!benchRedraw.compareAndSet(false, true)) return
        ui.postDelayed({
            benchRedraw.set(false)
            if (tab == 6) fillList()
        }, 120)
    }

    /** Benchmark / Teste de stress switch at the top of the tab. */
    private fun benchModes(box: LinearLayout, mode: Int) {
        val row = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        listOf("⏱  Benchmark", "🔥  Stress (experimental)").forEachIndexed { i, t ->
            row.addView(accentButton(t, i == mode).apply {
                setOnClickListener {
                    if (Bench.running || Stress.running) return@setOnClickListener
                    prefs.edit().putInt("bench_mode", i).apply()
                    fillList()
                }
            }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { if (i == 0) rightMargin = dp(6) })
        }
        box.addView(row)
    }

    private fun benchmark(box: LinearLayout) {
        val mode = if (Stress.running) 1 else if (Bench.running) 0 else prefs.getInt("bench_mode", 0)
        benchModes(box, mode)
        // the screen stays on while a test runs (turning it off would stop it)
        if (Bench.running || Stress.running) window.addFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        else applyDeckWindow()
        if (mode == 1) return stressScreen(box)
        val hist = Bench.history(this)
        val cur = Bench.current
        val running = Bench.running
        section(box, "Benchmark deste aparelho")
        note(box, "Mede a CPU (1 núcleo e todos), a memória e a escrita no armazenamento. Leva cerca de 20 segundos e só roda com esta aba aberta. O teste grava um arquivo de até 256 MB e o apaga no fim.")
        box.addView(accentButton(if (running) "■  Parar" else if (cur != null) "▶  Rodar de novo" else "▶  Iniciar benchmark", !running).apply {
            setOnClickListener {
                if (Bench.running) Bench.stop() else Bench.start(this@MainActivity) { benchChanged() }
                fillList()
            }
        }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { topMargin = dp(6); bottomMargin = dp(6) })
        Bench.error?.takeIf { it != "parado" }?.let { note(box, "⚠ $it", pal.orange) }
        fun value(r: Bench.Result?, i: Int) = when (i) {
            0 -> r?.cpuSingle; 1 -> r?.cpuMulti; 2 -> r?.memGbs; else -> r?.diskWrite
        } ?: 0.0
        val units = listOf(" pts", " pts", " GB/s", " MB/s")
        val colors = listOf(pal.amber, pal.amber, pal.indigo, pal.cyan)
        fun fmt(v: Double, u: String) = if (v <= 0) "—" else if (v >= 100) "%.0f%s".format(v, u) else "%.1f%s".format(v, u)
        Bench.steps.forEachIndexed { i, name ->
            val now = running && Bench.step == i
            val v = value(cur, i)
            val best = maxOf(hist.maxOfOrNull { value(it, i) } ?: 0.0, v)
            val pct = if (now) Bench.frac * 100.0 else if (v > 0 && best > 0) v / best * 100 else 0.0
            barRow(box, name, pct, colors[i], if (now) "%.0f%%".format(Bench.frac * 100) else fmt(v, units[i]))
        }
        if (cur != null && cur.cpuSingle > 0) {
            note(box, "${cur.cpu} · ${cur.threads} threads", pal.text)
            cur.maxTemp?.let { kv(box, "Bateria (máx. no teste)", "%.0f °C".format(it), pal.tempCol(it)) }
            cur.maxMhz?.let { kv(box, "Clock mais alto", "$it MHz") }
        }
        note(box, "A barra compara com o melhor resultado salvo. Pontos de CPU são comparáveis com o Mark II do PC.", pal.dim)
        if (hist.isNotEmpty()) {
            section(box, "Resultados anteriores")
            hist.take(10).forEach { r ->
                kv(box, r.date, "%.0f · %.0f pts · %.1f GB/s · %.0f MB/s".format(r.cpuSingle, r.cpuMulti, r.memGbs, r.diskWrite), pal.muted)
            }
            box.addView(accentButton("Apagar histórico", false).apply {
                setOnClickListener { Bench.clearHistory(this@MainActivity); fillList() }
            }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { topMargin = dp(8) })
        }
    }

    private fun details(box: LinearLayout) {
        val s = last
        if (s == null) {
            note(box, liveStatus)
            return
        }
        fun o(v: Double?, unit: String) = PanelView.opt(v, unit)
        section(box, "Processador")
        note(box, s.cpuName.trim(), pal.text)
        barRow(box, "Uso", s.cpuLoad, pal.indigo, "%.0f%%".format(s.cpuLoad))
        kv(box, "Temperatura", o(s.cpuTemp, " °C"), pal.tempCol(s.cpuTemp))
        kv(box, "Consumo", o(s.cpuPower, " W"))
        kv(box, "Clock médio", "%.2f GHz".format(s.cpuMhz / 1000.0))
        if (s.cores.isNotEmpty()) {
            section(box, "Threads (${s.cores.size})")
            s.cores.chunked(2).forEachIndexed { r, pair ->
                val row = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
                pair.forEachIndexed { k, load ->
                    val cell = LinearLayout(this).apply {
                        orientation = LinearLayout.VERTICAL
                        setPadding(if (k == 0) 0 else dp(8), 0, if (k == 0) dp(8) else 0, 0)
                    }
                    barRow(cell, "T${r * 2 + k}", load, pal.indigo, "%.0f%%".format(load))
                    row.addView(cell, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
                }
                if (pair.size == 1) row.addView(android.view.View(this), LinearLayout.LayoutParams(0, 0, 1f))
                box.addView(row)
            }
        }
        section(box, "Placa de vídeo")
        note(box, s.gpuName.trim().ifBlank { "GPU" }, pal.text)
        barRow(box, "Uso", s.gpuLoad ?: 0.0, pal.green, o(s.gpuLoad, "%"))
        kv(box, "Temperatura", o(s.gpuTemp, " °C"), pal.tempCol(s.gpuTemp))
        if (s.gpuHotspot != null) kv(box, "Hotspot", o(s.gpuHotspot, " °C"), pal.tempCol(s.gpuHotspot))
        kv(box, "Consumo", o(s.gpuPower, " W"))
        s.gpuClock?.let { kv(box, "Clock", "$it MHz") }
        s.gpuFan?.let { kv(box, "Ventoinha", "$it%") }
        if (s.vramUsed != null && s.vramTotal != null && s.vramTotal > 0) {
            barRow(box, "VRAM", s.vramUsed * 100.0 / s.vramTotal, pal.green, "${PanelView.gb(s.vramUsed)} / ${PanelView.gb(s.vramTotal)} GB")
        }
        if (s.vrBatteries.isNotEmpty()) {
            section(box, "SteamVR")
            for ((name, pct, charging) in s.vrBatteries) {
                val col = if (pct <= 15) pal.red else if (pct <= 30) pal.amber else pal.green
                barRow(box, if (charging) "$name · carregando" else name, pct, col, "%.0f%%".format(pct))
            }
        }
        section(box, "Memória")
        barRow(box, "RAM", s.ramPct, pal.amber, "${PanelView.gb(s.ramUsed)} / ${PanelView.gb(s.ramTotal)} GB")
        if (s.disks.isNotEmpty()) {
            section(box, "Discos")
            for ((name, used, total) in s.disks) {
                val pct = if (total > 0) used * 100.0 / total else 0.0
                barRow(box, name, pct, if (pct >= 90) pal.red else pal.cyan, "${PanelView.gb(used)} / ${PanelView.gb(total)} GB")
            }
        }
        if (s.fans.isNotEmpty()) {
            section(box, "Ventoinhas")
            for ((name, rpm) in s.fans) kv(box, name, "%.0f rpm".format(rpm))
        }
        section(box, "Rede e sistema")
        kv(box, "Download", PanelView.rate(s.netRx), pal.cyan)
        kv(box, "Upload", PanelView.rate(s.netTx), pal.cyan)
        kv(box, "Ligado há", PanelView.uptime(s.uptime))
        if (s.alerts.isNotEmpty()) {
            section(box, "Alertas")
            for (a in s.alerts) note(box, "⚠ $a", pal.red)
        }
    }

    private fun thisDevice(box: LinearLayout) {
        val d = lastDevice ?: runCatching { DeviceInfo.collect(this) }.getOrNull() ?: JSONObject()
        section(box, d.optString("name", DeviceInfo.name()))
        if (d.has("battery")) {
            val b = d.optDouble("battery")
            val col = if (b <= 15) pal.red else if (b <= 30) pal.orange else pal.green
            barRow(box, "Bateria", b, col, "%.0f%%".format(b) + if (d.optBoolean("charging")) " · carregando" else "")
        }
        if (d.has("battery_temp")) kv(box, "Temp. da bateria", "%.0f °C".format(d.optDouble("battery_temp")))
        if (d.has("thermal")) {
            val (txt, col) = when (d.optInt("thermal")) {
                0 -> "normal" to pal.green
                1 -> "morno" to pal.green
                2 -> "quente" to pal.yellow
                3 -> "muito quente" to pal.orange
                else -> "crítico" to pal.red
            }
            kv(box, "Aquecimento", txt, col)
        }
        if (d.has("cpu_temp")) kv(box, "Processador", "%.0f °C".format(d.optDouble("cpu_temp")))
        if (d.has("ram_total")) {
            val u = d.optLong("ram_used")
            val t = d.optLong("ram_total")
            barRow(box, "Memória", if (t > 0) u * 100.0 / t else 0.0, pal.amber, "${PanelView.gb(u)} / ${PanelView.gb(t)} GB")
        }
        if (d.has("storage_total")) {
            val f = d.optLong("storage_free")
            val t = d.optLong("storage_total")
            barRow(box, "Armazenamento", if (t > 0) (t - f) * 100.0 / t else 0.0, pal.cyan, "${PanelView.gb(f)} GB livres de ${PanelView.gb(t)}")
        }
        if (d.has("wifi_rssi")) {
            val r = d.optInt("wifi_rssi")
            val mbps = if (d.has("wifi_mbps")) " · ${d.optInt("wifi_mbps")} Mbit/s" else ""
            kv(box, "Wi-Fi", "${DeviceInfo.wifiQuality(r)} · $r dBm$mbps", if (r >= -67) pal.green else if (r >= -75) pal.yellow else pal.red)
        }
        if (d.has("uptime")) kv(box, "Ligado há", PanelView.uptime(d.optLong("uptime")))
        if (solo) note(box, "Modo sem PC: nada sai deste aparelho.")
        else note(box, if (shareDevice) "Estes números também aparecem no Mark II do PC (dá para desligar em Ajustes)." else "Não estão sendo enviados ao PC (ligue em Ajustes).")
    }

    private fun settings(box: LinearLayout) {
        if (solo) {
            section(box, "Modo sem PC")
            note(box, "O app mostra só o status deste aparelho e não usa a rede.")
            box.addView(accentButton("Conectar a um PC", true).apply {
                setOnClickListener {
                    prefs.edit().putBoolean("solo", false).apply()
                    if (token.isNotEmpty()) { tab = 0; showPanel() } else showConnect(null)
                }
            }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT))
            section(box, "Aparência")
            val themeName = Themes.choices().firstOrNull { it.first == Themes.selectedKey(this) }?.second ?: "—"
            kv(box, "Tema", themeName)
            box.addView(accentButton("Trocar tema", false).apply { setOnClickListener { pickTheme() } }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT))
            cameraCheck(box)
            lockSection(box)
            val ver = runCatching { packageManager.getPackageInfo(packageName, 0).versionName }.getOrNull() ?: "?"
            note(box, "Mark II para Android v$ver", pal.dim)
            return
        }
        section(box, "Conexão")
        kv(box, "PC", last?.host ?: "—")
        kv(box, "Endereço", address)
        kv(box, "Situação", liveStatus, if (liveStatus == "ao vivo") pal.green else pal.muted)
        section(box, "Aparência")
        val themeName = Themes.choices().firstOrNull { it.first == Themes.selectedKey(this) }?.second ?: "—"
        kv(box, "Tema", themeName)
        box.addView(accentButton("Trocar tema", false).apply { setOnClickListener { pickTheme() } }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT))
        section(box, "Privacidade")
        box.addView(android.widget.CheckBox(this).apply {
            text = "Mostrar a bateria e o status deste aparelho no Mark II do PC"
            setTextColor(pal.text)
            Compat.tintCheck(this, pal.amber)
            isChecked = shareDevice
            setOnCheckedChangeListener { _, v -> prefs.edit().putBoolean("share_device", v).apply() }
        })
        note(box, "O app lê os números do PC. Na aba Deck ele só diz qual botão foi apertado; o que cada botão faz é definido no PC, e só funciona se \"Permitir botões\" estiver ligado lá.")
        section(box, "Deck")
        fun check(t: String, key: String, def: Boolean, after: () -> Unit = {}) = box.addView(android.widget.CheckBox(this).apply {
            text = t
            setTextColor(pal.text)
            Compat.tintCheck(this, pal.amber)
            isChecked = prefs.getBoolean(key, def)
            setOnCheckedChangeListener { _, v -> prefs.edit().putBoolean(key, v).apply(); after() }
        })
        box.addView(accentButton("✎ Editar os botões", true).apply {
            setOnClickListener { selectTab(4); startEdit(null) }
        }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT))
        note(box, "Também dá para segurar o dedo num botão do deck para editá-lo. Precisa de \"Permitir editar os botões pelo app\" ligado no Mark II do PC.", pal.dim)
        check("Tela sempre ligada na aba Deck", "deck_awake", true)
        check("Tela cheia na aba Deck (deslize da borda para ver as barras)", "deck_full", true)
        check("Abrir o Mark II ao ligar o aparelho / como tela inicial", "as_home", false) { setHome(prefs.getBoolean("as_home", false)) }
        note(box, "Como tela inicial, o botão Home abre o Mark II (o Android pergunta qual usar: escolha Mark II e \"Sempre\"). Para voltar ao normal, desmarque aqui.", pal.dim)
        section(box, "Aparência do deck")
        choice(box, "Colunas", listOf("Como no PC", "3", "4", "5", "6", "7", "8"), listOf(0, 3, 4, 5, 6, 7, 8).indexOf(prefs.getInt("deck_cols", 0)).coerceAtLeast(0)) {
            prefs.edit().putInt("deck_cols", listOf(0, 3, 4, 5, 6, 7, 8)[it]).apply()
        }
        choice(box, "Formato dos botões", listOf("Arredondado", "Quadrado", "Redondo"), prefs.getInt("deck_shape", 0)) {
            prefs.edit().putInt("deck_shape", it).apply()
        }
        val sizes = listOf(0.85f, 1f, 1.2f, 1.4f)
        choice(box, "Tamanho do texto", listOf("Pequeno", "Normal", "Grande", "Enorme"), sizes.indexOf(prefs.getFloat("deck_text", 1f)).coerceAtLeast(0)) {
            prefs.edit().putFloat("deck_text", sizes[it]).apply()
        }
        check("Mostrar os nomes nos botões", "deck_labels", true)
        check("Mostrar a faixa com os números do PC e o relógio", "deck_header", true)
        check("Cada botão com a sua cor (desmarcado: todos na cor do tema)", "deck_colors", true)
        check("Vibrar ao tocar", "deck_haptics", true)
        cameraCheck(box)
        lockSection(box)
        box.addView(accentButton("Usar sem PC", false).apply {
            setOnClickListener {
                polling.set(false)
                prefs.edit().putBoolean("solo", true).apply()
                last = null
                hist.clear()
                tab = 2
                showPanel()
            }
        }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { topMargin = dp(8) })
        section(box, "Sair")
        box.addView(accentButton("Desconectar deste PC", false).apply {
            setTextColor(pal.red)
            setOnClickListener {
                prefs.edit().remove("token").apply()
                last = null
                hist.clear()
                showConnect(null)
            }
        }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT))
        val ver = runCatching { packageManager.getPackageInfo(packageName, 0).versionName }.getOrNull() ?: "?"
        note(box, "Mark II para Android v$ver", pal.dim)
    }

    // ---------------------------------------------------------------- refresh
    private fun startPolling() {
        if (!polling.compareAndSet(false, true)) return
        io.execute {
            var fails = 0
            var round = 0
            while (polling.get()) {
                round++
                // Deck buttons: on entering the tab, then every 5 s (edits to deck.json show up by themselves)
                if (!solo && tab == 4 && !editing && (deckData == null || round % 5 == 0)) {
                    val dr = runCatching { Api.deck(address, token) }
                    val de = dr.exceptionOrNull()
                    ui.post {
                        if (editing) return@post
                        dr.onSuccess { d ->
                            deckData = d
                            deckMsg = when {
                                !d.enabled -> "Os botões estão desligados no PC.\nNo Mark II: Configurações → Celular e óculos → Permitir botões (stream deck) → Salvar."
                                d.buttons.isEmpty() -> "O deck.json do PC não tem botões (ou tem um erro). No Mark II: Configurações → Editar botões."
                                else -> null
                            }
                        }
                        if (de is Api.HttpError && de.code == 404) deckMsg = "O Mark II do PC é antigo e não tem o stream deck. Atualize o Mark II no PC."
                        else if (de != null && deckData == null) deckMsg = "Sem conexão com o PC para buscar os botões…"
                        if (tab == 4) fillDeck()
                    }
                }
                val me = runCatching { DeviceInfo.collect(this) }.getOrNull()
                if (solo) {
                    // no PC: refresh this device only, no network at all
                    ui.post {
                        if (panel == null) return@post
                        lastDevice = me
                        if (tab == 2) fillList()
                    }
                    Thread.sleep(2000)
                    continue
                }
                val r = runCatching { Api.snapshot(address, token, if (shareDevice) me else null) }
                val e = r.exceptionOrNull()
                if (e is Api.HttpError && e.code == 401) {
                    polling.set(false)
                    prefs.edit().remove("token").apply()
                    ui.post { showConnect("O PC removeu este aparelho. Pareie de novo com o PIN.") }
                    break
                }
                fails = if (r.isSuccess) 0 else fails + 1
                ui.post {
                    if (panel == null) return@post
                    lastDevice = me
                    deviceLine = me?.let { d ->
                        listOfNotNull(
                            d.optString("name").ifBlank { null },
                            if (d.has("battery")) "bateria %.0f%%".format(d.optDouble("battery")) else null,
                            if (d.has("wifi_rssi")) "Wi-Fi ${DeviceInfo.wifiQuality(d.optInt("wifi_rssi"))}" else null,
                        ).joinToString(" · ")
                    } ?: ""
                    r.onSuccess {
                        last = it
                        hist.addLast(it.cpuLoad)
                        while (hist.size > 30) hist.removeFirst()
                        liveStatus = "ao vivo"
                    }
                    if (r.isFailure) liveStatus = if (fails > 2) "sem conexão com o PC (o Mark II está aberto?)" else "reconectando…"
                    when (tab) {
                        0 -> panel?.let { pv ->
                            pv.cpuHist = hist.toList()
                            pv.device = deviceLine
                            pv.status = liveStatus
                            pv.snap = last
                        }
                        4 -> deck?.let { dv ->
                            dv.snap = last
                            dv.status = liveStatus
                        }
                        1, 2 -> fillList()
                    }
                }
                Thread.sleep(1000)
            }
        }
    }
}

/** Thin rounded progress bar used in the list tabs. */
class BarView(context: Context, private val pct: Double, private val color: Int, private val track: Int) : android.view.View(context) {
    private val p = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
    private val r = android.graphics.RectF()

    override fun onDraw(c: android.graphics.Canvas) {
        val h = height.toFloat()
        p.color = track
        r.set(0f, 0f, width.toFloat(), h)
        c.drawRoundRect(r, h / 2, h / 2, p)
        val k = (pct.coerceIn(0.0, 100.0) / 100.0).toFloat()
        if (k > 0) {
            p.color = color
            r.set(0f, 0f, width * k, h)
            c.drawRoundRect(r, h / 2, h / 2, p)
        }
    }
}

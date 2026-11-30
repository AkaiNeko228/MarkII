package com.akaineko.markii

import android.app.Activity
import android.app.AlertDialog
import android.graphics.drawable.GradientDrawable
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.AdapterView
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Spinner
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject

/**
 * Editor of one stream deck button: name, icon, color and what it does on the PC.
 * Works on a copy of the whole deck.json and hands it to [save]; the PC validates
 * it and answers with an error message (shown here) or the deck it saved.
 */
class DeckEditor(
    private val act: Activity,
    private val pal: Palette,
    private val full: JSONObject,
    /** Button to edit; == number of buttons for a new one. */
    private val index: Int,
    /** Sends the new deck; calls back with null when saved, or the PC's error. */
    private val save: (JSONObject, (String?) -> Unit) -> Unit,
) {
    companion object {
        val TYPES = listOf(
            "media" to "Tecla de mídia (música, volume)",
            "keys" to "Atalho de teclado",
            "open" to "Abrir programa, pasta ou site",
            "text" to "Digitar um texto",
            "lock" to "Bloquear o PC",
            "rgb_saved" to "Reaplicar o RGB salvo",
        )
        val MEDIA = listOf(
            "play_pause" to "Play / Pause", "next" to "Próxima", "prev" to "Anterior", "stop" to "Parar",
            "vol_up" to "Volume +", "vol_down" to "Volume −", "mute" to "Mudo",
        )
        private val MEDIA_ICON = mapOf("play_pause" to "play", "next" to "next", "prev" to "prev", "stop" to "stop", "vol_up" to "vol_up", "vol_down" to "vol_down", "mute" to "mute")
        private val TYPE_ICON = mapOf("keys" to "keys", "open" to "app", "text" to "chat", "lock" to "lock", "rgb_saved" to "rgb")
        val COLORS = listOf("", "#5b8def", "#3ecf8e", "#8e7cf0", "#f05b7a", "#f0b35b", "#4fc3d9", "#e86bf0", "#ff7a3d", "#9aa4b2")
    }

    private val d = act.resources.displayMetrics.density
    private fun dp(v: Int) = (v * d).toInt()
    private val list: List<JSONObject> = full.optJSONArray("buttons").let { a -> (0 until (a?.length() ?: 0)).map { JSONObject(a!!.getJSONObject(it).toString()) } }
    private val isNew = index >= list.size
    private val orig: JSONObject = if (isNew) JSONObject() else list[index]

    private var icon = orig.optString("icon")
    private var color = orig.optString("color")
    private var type = orig.optJSONObject("action")?.optString("type") ?: "media"

    fun show() {
        val b = AlertDialog.Builder(act, Compat.dialogTheme(pal.light))
        val ctx = b.context
        val col = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL; setPadding(dp(20), dp(8), dp(20), dp(8)) }
        fun title(t: String) = col.addView(TextView(ctx).apply {
            text = t.uppercase()
            textSize = 12f
            setTextColor(pal.amber)
            setPadding(0, dp(14), 0, dp(4))
        })
        fun edit(hint: String, value: String, multi: Boolean = false) = EditText(ctx).apply {
            this.hint = hint
            setText(value)
            textSize = 16f
            inputType = if (multi) InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE else InputType.TYPE_CLASS_TEXT
            if (!multi) setSingleLine()
            Compat.tintEdit(this, pal.amber)
        }

        title("Nome")
        val name = edit("ex.: Spotify, Discord mudo…", orig.optString("label"))
        col.addView(name, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))

        title("Ícone")
        val picker = DeckView(ctx).apply {
            this.pal = this@DeckEditor.pal
            showHeader = false
            showLabels = false
            columns = 11
            buttons = DeckView.ICONS.map { DeckButton(it, "Aa", it, color) }
            selectedId = icon
            onPress = { btn -> icon = btn.id; selectedId = icon }
        }
        col.addView(picker, LinearLayout.LayoutParams(MATCH_PARENT, dp(124)))

        title("Cor")
        val swatches = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
        fun paintSwatches() {
            for (i in 0 until swatches.childCount) {
                val c = COLORS[i]
                swatches.getChildAt(i).background = GradientDrawable().apply {
                    shape = GradientDrawable.OVAL
                    setColor(if (c.isEmpty()) pal.amber else android.graphics.Color.parseColor(c))
                    val on = c == this@DeckEditor.color
                    setStroke(dp(if (on) 3 else 1), if (on) pal.text else pal.line)
                }
            }
            picker.buttons = DeckView.ICONS.map { DeckButton(it, "Aa", it, color) }
        }
        for (c in COLORS) {
            swatches.addView(View(ctx).apply {
                contentDescription = c.ifEmpty { "cor do tema" }
                setOnClickListener { color = c; paintSwatches() }
            }, LinearLayout.LayoutParams(dp(34), dp(34)).apply { rightMargin = dp(8) })
        }
        paintSwatches()
        col.addView(swatches)
        col.addView(TextView(ctx).apply { text = "A primeira bolinha usa a cor do tema."; textSize = 12f; setTextColor(pal.muted) })

        title("O que ele faz no PC")
        val typeSpin = Spinner(ctx)
        typeSpin.adapter = ArrayAdapter(ctx, android.R.layout.simple_spinner_item, TYPES.map { it.second }).apply {
            setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item)
        }
        typeSpin.setSelection(TYPES.indexOfFirst { it.first == type }.coerceAtLeast(0))
        col.addView(typeSpin, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        val params = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
        col.addView(params)

        val action = orig.optJSONObject("action") ?: JSONObject()
        val mediaSpin = Spinner(ctx).apply {
            adapter = ArrayAdapter(ctx, android.R.layout.simple_spinner_item, MEDIA.map { it.second }).apply {
                setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item)
            }
            setSelection(MEDIA.indexOfFirst { it.first == action.optString("key") }.coerceAtLeast(0))
        }
        val keys = edit("ex.: ctrl+shift+m, win+d, alt+tab, f5", action.optString("keys"))
        val target = edit("programa, pasta ou site (ex.: spotify.exe, C:\\Jogos, https://…)", action.optString("target"))
        val args = edit("argumentos (opcional)", action.optString("args"))
        val text = edit("texto que será digitado (Enter = nova linha)", action.optString("text"), multi = true)
        fun help(t: String) = TextView(ctx).apply { this.text = t; textSize = 12f; setTextColor(pal.muted); setPadding(0, dp(2), 0, dp(4)) }

        fun showParams() {
            params.removeAllViews()
            val lp = LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT)
            when (type) {
                "media" -> params.addView(mediaSpin, lp)
                "keys" -> {
                    params.addView(keys, lp)
                    params.addView(help("Teclas: ctrl, shift, alt, win, letras, números, f1–f24, esc, tab, enter, space, setas (left/up/right/down), home, end, pgup, pgdn, del, printscreen.\nTeclado numérico: num0–num9, num-, numplus, num*, num/, num., numlock."))
                }
                "open" -> {
                    params.addView(target, lp)
                    params.addView(args, lp)
                    params.addView(help("Igual a dar dois cliques no PC. Links: http, https ou steam://."))
                }
                "text" -> params.addView(text, lp)
                "lock" -> params.addView(help("Bloqueia o Windows, como Win+L."))
                "rgb_saved" -> params.addView(help("Reaplica as cores salvas na aba RGB do Mark II."))
            }
        }
        showParams()
        typeSpin.onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
            override fun onItemSelected(p: AdapterView<*>?, v: View?, pos: Int, id: Long) {
                if (TYPES[pos].first != type) { type = TYPES[pos].first; showParams() }
            }
            override fun onNothingSelected(p: AdapterView<*>?) {}
        }

        val error = TextView(ctx).apply { textSize = 14f; setTextColor(pal.red); setPadding(0, dp(10), 0, 0); visibility = View.GONE }
        col.addView(error)

        var dialog: AlertDialog? = null
        fun send(deck: JSONObject) {
            error.visibility = View.GONE
            dialog?.getButton(AlertDialog.BUTTON_POSITIVE)?.isEnabled = false
            save(deck) { err ->
                dialog?.getButton(AlertDialog.BUTTON_POSITIVE)?.isEnabled = true
                if (err == null) dialog?.dismiss() else { error.text = err; error.visibility = View.VISIBLE }
            }
        }
        fun deckWith(buttons: List<JSONObject>) = JSONObject(full.toString()).put("buttons", JSONArray().also { a -> buttons.forEach { a.put(it) } })

        if (!isNew) {
            // order: move this button one place
            val row = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL; setPadding(0, dp(12), 0, 0) }
            row.addView(TextView(ctx).apply { this.text = "Posição ${index + 1} de ${list.size}"; textSize = 14f; setTextColor(pal.muted) }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
            fun move(delta: Int) = Button(ctx).apply {
                this.text = if (delta < 0) "◀ Antes" else "Depois ▶"
                isAllCaps = false
                isEnabled = index + delta in list.indices
                setOnClickListener {
                    val l = list.toMutableList()
                    val x = l.removeAt(index)
                    l.add(index + delta, x)
                    send(deckWith(l))
                }
            }
            row.addView(move(-1))
            row.addView(move(1))
            col.addView(row)
        }

        val scroll = ScrollView(ctx).apply { addView(col) }
        b.setTitle(if (isNew) "Novo botão" else "Editar botão")
            .setView(scroll)
            .setPositiveButton("Salvar", null)
            .setNegativeButton("Cancelar", null)
        if (!isNew) b.setNeutralButton("Apagar", null)
        val dlg = b.create()
        dialog = dlg
        dlg.setOnShowListener {
            dlg.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                val act2 = JSONObject().put("type", type)
                when (type) {
                    "media" -> act2.put("key", MEDIA[mediaSpin.selectedItemPosition.coerceAtLeast(0)].first)
                    "keys" -> act2.put("keys", keys.text.toString().trim())
                    "open" -> act2.put("target", target.text.toString().trim()).put("args", args.text.toString().trim())
                    "text" -> act2.put("text", text.text.toString())
                }
                // sensible name and icon when left empty
                var label = name.text.toString().trim()
                if (label.isEmpty()) label = when (type) {
                    "media" -> MEDIA[mediaSpin.selectedItemPosition.coerceAtLeast(0)].second
                    "keys" -> keys.text.toString().trim()
                    "open" -> target.text.toString().trim().substringAfterLast('\\').substringAfterLast('/').substringBeforeLast('.').ifEmpty { "Abrir" }
                    "text" -> text.text.toString().trim().take(20)
                    else -> TYPES.first { it.first == type }.second
                }
                val ic = if (isNew && icon.isEmpty()) (if (type == "media") MEDIA_ICON[act2.optString("key")] else TYPE_ICON[type]) ?: "" else icon
                val id = if (isNew) "b" + java.lang.Long.toString(System.currentTimeMillis(), 36) else orig.optString("id")
                val btn = JSONObject().put("id", id).put("label", label).put("icon", ic).put("color", color).put("action", act2)
                val l = list.toMutableList()
                if (isNew) l.add(btn) else l[index] = btn
                send(deckWith(l))
            }
            dlg.getButton(AlertDialog.BUTTON_NEUTRAL)?.apply {
                setTextColor(pal.red)
                setOnClickListener {
                    AlertDialog.Builder(act, Compat.dialogTheme(pal.light))
                        .setMessage("Apagar o botão \"${orig.optString("label")}\"?")
                        .setPositiveButton("Apagar") { _, _ -> send(deckWith(list.filterIndexed { i, _ -> i != index })) }
                        .setNegativeButton("Cancelar", null)
                        .show()
                }
            }
        }
        dlg.show()
    }
}

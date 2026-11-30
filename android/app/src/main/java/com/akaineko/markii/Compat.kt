package com.akaineko.markii

import android.app.AlertDialog
import android.content.res.ColorStateList
import android.graphics.PorterDuff
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.view.View
import android.view.Window
import android.widget.CheckBox
import android.widget.EditText
import android.widget.TextView

/**
 * The few calls that need Android 5+ (tints, bar colors, letter spacing), with an
 * Android 4.4 fallback, so the same app runs on headsets and on old tablets.
 */
object Compat {
    val modern get() = Build.VERSION.SDK_INT >= 21

    fun tintButton(v: View, color: Int, density: Float) {
        if (modern) {
            v.backgroundTintList = ColorStateList.valueOf(color)
        } else {
            v.background = GradientDrawable().apply {
                setColor(color)
                cornerRadius = 6 * density
            }
            v.minimumHeight = (44 * density).toInt()
        }
    }

    fun tintEdit(e: EditText, color: Int) {
        if (modern) e.backgroundTintList = ColorStateList.valueOf(color)
        else e.background?.mutate()?.setColorFilter(color, PorterDuff.Mode.SRC_ATOP)
    }

    fun tintCheck(c: CheckBox, color: Int) {
        if (modern) c.buttonTintList = ColorStateList.valueOf(color)
    }

    fun spacing(t: TextView, em: Float) {
        if (modern) t.letterSpacing = em
    }

    @Suppress("DEPRECATION")
    fun bars(w: Window, color: Int) {
        if (modern) {
            w.statusBarColor = color
            w.navigationBarColor = color
        }
    }

    fun dialogTheme(light: Boolean): Int = when {
        modern && light -> android.R.style.Theme_Material_Light_Dialog_Alert
        modern -> android.R.style.Theme_Material_Dialog_Alert
        light -> AlertDialog.THEME_HOLO_LIGHT
        else -> AlertDialog.THEME_HOLO_DARK
    }
}

package dev.renandrop.app

import android.graphics.Color

enum class ThemeMode(val key: String, val label: String) {
    AUTO("auto", "Automático"), LIGHT("light", "Claro"), DARK("dark", "Escuro");

    companion object {
        fun of(key: String?): ThemeMode = entries.firstOrNull { it.key == key } ?: AUTO
    }
}

fun isDarkTheme(mode: ThemeMode, systemDark: Boolean): Boolean = when (mode) {
    ThemeMode.AUTO -> systemDark
    ThemeMode.LIGHT -> false
    ThemeMode.DARK -> true
}

/** Tokens da UI nova: claro/escuro do sistema, azul único como destaque, fonte do sistema. */
class Palette(val dark: Boolean) {
    val bg = Color.parseColor(if (dark) "#121316" else "#F5F6F8")
    val surface = Color.parseColor(if (dark) "#1C1D21" else "#FFFFFF")
    val surface2 = Color.parseColor(if (dark) "#26282D" else "#EEF0F3")
    val border = Color.parseColor(if (dark) "#33363D" else "#E0E3E9")
    val text = Color.parseColor(if (dark) "#ECEDEF" else "#1B1E24")
    val muted = Color.parseColor(if (dark) "#A3A8B2" else "#5B626E")
    val accent = Color.parseColor(if (dark) "#6AA0FF" else "#1F5FE0")
    val accentSoft = Color.parseColor(if (dark) "#1F2E4D" else "#E4ECFD")
    val ok = Color.parseColor(if (dark) "#4CD08A" else "#15803D")
    val warn = Color.parseColor(if (dark) "#F0B252" else "#B26A00")
    val bad = Color.parseColor(if (dark) "#FF8A94" else "#C62828")
    val scrim = Color.argb(115, 8, 10, 18)
    val onAccent = Color.parseColor(if (dark) "#0B1220" else "#FFFFFF")
}

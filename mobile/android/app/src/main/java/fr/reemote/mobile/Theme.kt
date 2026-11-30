package fr.reemote.mobile

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

// Mêmes couleurs que l'application de bureau.
val Bg = Color(0xFF0E1118)
val Panel = Color(0xFF141822)
val CardColor = Color(0xFF1B202D)
val Border = Color(0xFF2A3142)
val TextColor = Color(0xFFE8EBF2)
val Muted = Color(0xFF8C95A8)
val Accent = Color(0xFF5B8CFF)
val Success = Color(0xFF34D399)
val Warning = Color(0xFFFFB44D)
val Danger = Color(0xFFF85E5E)

@Composable
fun ReemoteTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = darkColorScheme(
            primary = Accent,
            onPrimary = Color.White,
            secondary = Color(0xFF7C4DFF),
            background = Bg,
            onBackground = TextColor,
            surface = Panel,
            onSurface = TextColor,
            surfaceVariant = CardColor,
            onSurfaceVariant = Muted,
            surfaceContainer = Panel,
            surfaceContainerHigh = CardColor,
            surfaceContainerHighest = CardColor,
            outline = Border,
            error = Danger,
        ),
        content = content,
    )
}

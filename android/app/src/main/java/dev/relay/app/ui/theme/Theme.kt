package dev.relay.app.ui.theme

import android.os.Build
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

val Indigo = Color(0xFF5B5BF0)
val Violet = Color(0xFF9333EA)

private val DarkColors = darkColorScheme(
    primary = Color(0xFFB7B4FF),
    onPrimary = Color(0xFF1E1678),
    primaryContainer = Color(0xFF3A33B8),
    onPrimaryContainer = Color(0xFFE2DFFF),
    secondary = Color(0xFFC9C3DC),
    background = Color(0xFF0F1115),
    onBackground = Color(0xFFE6E1E9),
    surface = Color(0xFF0F1115),
    onSurface = Color(0xFFE6E1E9),
    surfaceContainerLowest = Color(0xFF0B0C10),
    surfaceContainerLow = Color(0xFF15171D),
    surfaceContainer = Color(0xFF1A1C23),
    surfaceContainerHigh = Color(0xFF22252D),
    surfaceContainerHighest = Color(0xFF2B2E37),
    onSurfaceVariant = Color(0xFFA9A6B5),
    outlineVariant = Color(0xFF2E313A),
)

private val LightColors = lightColorScheme(
    primary = Color(0xFF4F46E5),
    onPrimary = Color.White,
    primaryContainer = Color(0xFFE2DFFF),
    onPrimaryContainer = Color(0xFF14006E),
)

private val RelayTypography = Typography().run {
    copy(
        headlineLarge = headlineLarge.copy(fontWeight = FontWeight.SemiBold, letterSpacing = (-0.5).sp),
        headlineMedium = headlineMedium.copy(fontWeight = FontWeight.SemiBold, letterSpacing = (-0.25).sp),
        titleLarge = titleLarge.copy(fontWeight = FontWeight.SemiBold),
        labelLarge = labelLarge.copy(fontWeight = FontWeight.SemiBold),
        displayLarge = TextStyle(fontSize = 64.sp, fontWeight = FontWeight.Light, letterSpacing = (-1.5).sp),
    )
}

@Composable
fun RelayTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val context = LocalContext.current
    val colors = when {
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.S ->
            if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        dark -> DarkColors
        else -> LightColors
    }
    MaterialTheme(colorScheme = colors, typography = RelayTypography, content = content)
}

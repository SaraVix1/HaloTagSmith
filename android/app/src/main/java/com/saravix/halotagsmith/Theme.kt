package com.saravix.halotagsmith

import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.core.view.WindowCompat

private val Light = lightColorScheme(
    primary = Color(0xFF1F76B4),
    onPrimary = Color.White,
    primaryContainer = Color(0xFFE6F1F9),
    onPrimaryContainer = Color(0xFF1F76B4),
    secondaryContainer = Color(0xFFE6F1F9),
    onSecondaryContainer = Color(0xFF1F76B4),
    tertiary = Color(0xFFB8284F),
    background = Color.White,
    onBackground = Color(0xFF0A0A0A),
    surface = Color.White,
    onSurface = Color(0xFF0A0A0A),
    surfaceVariant = Color(0xFFF3F4F6),
    onSurfaceVariant = Color(0xFF666666),
    surfaceContainerLow = Color.White,
    surfaceContainer = Color(0xFFF3F4F6),
    surfaceContainerHigh = Color.White,
    surfaceContainerHighest = Color(0xFFF3F4F6),
    outline = Color(0xFFC3C7CC),
    outlineVariant = Color(0xFFDCDFE3),
    inverseSurface = Color(0xFF1C1C1E),
    inverseOnSurface = Color(0xFFFAFAFA),
    inversePrimary = Color(0xFF6FB6E8),
    error = Color(0xFFC80010),
)

private val Dark = darkColorScheme(
    primary = Color(0xFF3D9BDE),
    onPrimary = Color(0xFF0A0A0A),
    primaryContainer = Color(0xFF12293A),
    onPrimaryContainer = Color(0xFF6FB6E8),
    secondaryContainer = Color(0xFF12293A),
    onSecondaryContainer = Color(0xFF6FB6E8),
    tertiary = Color(0xFFF2809C),
    background = Color(0xFF0A0A0A),
    onBackground = Color(0xFFFAFAFA),
    surface = Color(0xFF0A0A0A),
    onSurface = Color(0xFFFAFAFA),
    surfaceVariant = Color(0xFF1C1C1E),
    onSurfaceVariant = Color(0xFFA8A8A8),
    surfaceContainerLow = Color(0xFF161618),
    surfaceContainer = Color(0xFF1C1C1E),
    surfaceContainerHigh = Color(0xFF1C1C1E),
    surfaceContainerHighest = Color(0xFF1C1C1E),
    outline = Color(0xFF4A4A4E),
    outlineVariant = Color(0xFF343437),
    inverseSurface = Color(0xFFF3F4F6),
    inverseOnSurface = Color(0xFF0A0A0A),
    inversePrimary = Color(0xFF1F76B4),
    error = Color(0xFFFF6B72),
)

private val Geist = FontFamily(
    Font(R.font.geist_regular, FontWeight.Normal),
    Font(R.font.geist_medium, FontWeight.Medium),
    Font(R.font.geist_semibold, FontWeight.SemiBold),
)

private fun TextStyle.geist() = copy(fontFamily = Geist)

private val Letters = Typography().run {
    copy(
        headlineMedium = headlineMedium.geist().copy(fontWeight = FontWeight.SemiBold),
        titleLarge = titleLarge.geist().copy(fontWeight = FontWeight.SemiBold),
        titleMedium = titleMedium.geist().copy(fontWeight = FontWeight.SemiBold),
        titleSmall = titleSmall.geist().copy(fontWeight = FontWeight.SemiBold),
        bodyLarge = bodyLarge.geist(),
        bodyMedium = bodyMedium.geist(),
        bodySmall = bodySmall.geist(),
        headlineSmall = headlineSmall.geist(),
        labelLarge = labelLarge.geist().copy(fontWeight = FontWeight.SemiBold),
        labelMedium = labelMedium.geist(),
        labelSmall = labelSmall.geist(),
    )
}

@Composable
fun TagsmithTheme(look: Look, content: @Composable () -> Unit) {
    val dark = if (look == Look.System) isSystemInDarkTheme() else look == Look.Dark
    val view = LocalView.current
    val window = LocalActivity.current?.window
    // The clock and the battery sign, on our background.
    if (window != null) SideEffect {
        WindowCompat.getInsetsController(window, view).run { isAppearanceLightStatusBars = !dark; isAppearanceLightNavigationBars = !dark }
    }
    MaterialTheme(colorScheme = if (dark) Dark else Light, typography = Letters, content = content)
}

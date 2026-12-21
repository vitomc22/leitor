package br.leitor.ui.theme

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import br.leitor.R

enum class ReaderThemeMode(val nativeId: Int, val label: String) {
    LUMINA(3, "Lumina"),
    SEPIA(1, "Sépia"),
    PAPER(0, "Papel"),
    INVERTED(2, "OLED"),
}

@Immutable
data class LuminaPalette(
    val isDark: Boolean,
    val surface: Color,
    val surfaceLowest: Color,
    val surfaceLow: Color,
    val surfaceContainer: Color,
    val surfaceHigh: Color,
    val surfaceHighest: Color,
    val surfaceBright: Color,
    val onSurface: Color,
    val onSurfaceVariant: Color,
    val outline: Color,
    val outlineVariant: Color,
    val primary: Color,
    val onPrimary: Color,
    val primaryContainer: Color,
    val onPrimaryContainer: Color,
    val primaryFixed: Color,
    val secondary: Color,
    val tertiary: Color,
    val error: Color,
    val pdfCanvas: Color,
)

val LuminaDarkPalette = LuminaPalette(
    isDark = true,
    surface = Color(0xFF101418),
    surfaceLowest = Color(0xFF0B0E13),
    surfaceLow = Color(0xFF191C21),
    surfaceContainer = Color(0xFF1D2025),
    surfaceHigh = Color(0xFF272A2F),
    surfaceHighest = Color(0xFF32353A),
    surfaceBright = Color(0xFF36393F),
    onSurface = Color(0xFFE1E2E9),
    onSurfaceVariant = Color(0xFFC2C8C5),
    outline = Color(0xFF8C9290),
    outlineVariant = Color(0xFF424846),
    primary = Color(0xFFB3CCC6),
    onPrimary = Color(0xFF1E3431),
    primaryContainer = Color(0xFF8BA39E),
    onPrimaryContainer = Color(0xFF233936),
    primaryFixed = Color(0xFFCFE8E2),
    secondary = Color(0xFFB9C8DB),
    tertiary = Color(0xFFE0C29F),
    error = Color(0xFFFFB4AB),
    pdfCanvas = Color(0xFF0C0F13),
)

val LuminaSepiaPalette = LuminaPalette(
    isDark = false,
    surface = Color(0xFFF4ECD8),
    surfaceLowest = Color(0xFFEBE0C6),
    surfaceLow = Color(0xFFEFE5CD),
    surfaceContainer = Color(0xFFE9DEC3),
    surfaceHigh = Color(0xFFE2D6BA),
    surfaceHighest = Color(0xFFDACDB0),
    surfaceBright = Color(0xFFD3C5A6),
    onSurface = Color(0xFF2B2116),
    onSurfaceVariant = Color(0xFF54483A),
    outline = Color(0xFF85786A),
    outlineVariant = Color(0xFFCDBFA5),
    primary = Color(0xFF4C635F),
    onPrimary = Color(0xFFFFFFFF),
    primaryContainer = Color(0xFF6B5433),
    onPrimaryContainer = Color(0xFFFBF5E6),
    primaryFixed = Color(0xFF354B47),
    secondary = Color(0xFF5B5F46),
    tertiary = Color(0xFF8A4F1F),
    error = Color(0xFFBA1A1A),
    pdfCanvas = Color(0xFFF6ECD2),
)

val LuminaPaperPalette = LuminaPalette(
    isDark = false,
    surface = Color(0xFFF7F9F8),
    surfaceLowest = Color(0xFFECEFED),
    surfaceLow = Color(0xFFF1F4F3),
    surfaceContainer = Color(0xFFEBEEED),
    surfaceHigh = Color(0xFFE5E9E7),
    surfaceHighest = Color(0xFFDFE3E1),
    surfaceBright = Color(0xFFD8DCDA),
    onSurface = Color(0xFF191C1C),
    onSurfaceVariant = Color(0xFF414847),
    outline = Color(0xFF717877),
    outlineVariant = Color(0xFFC1C8C6),
    primary = Color(0xFF4C635F),
    onPrimary = Color(0xFFFFFFFF),
    primaryContainer = Color(0xFF4C635F),
    onPrimaryContainer = Color(0xFFFFFFFF),
    primaryFixed = Color(0xFF354B47),
    secondary = Color(0xFF526070),
    tertiary = Color(0xFF715A3D),
    error = Color(0xFFBA1A1A),
    pdfCanvas = Color(0xFFFFFFFF),
)

val LuminaInvertedPalette = LuminaPalette(
    isDark = true,
    surface = Color(0xFF000000),
    surfaceLowest = Color(0xFF000000),
    surfaceLow = Color(0xFF0D0D0D),
    surfaceContainer = Color(0xFF141414),
    surfaceHigh = Color(0xFF1F1F1F),
    surfaceHighest = Color(0xFF2A2A2A),
    surfaceBright = Color(0xFF333333),
    onSurface = Color(0xFFECEEF2),
    onSurfaceVariant = Color(0xFFBDC2C9),
    outline = Color(0xFF8A8F96),
    outlineVariant = Color(0xFF32363C),
    primary = Color(0xFFB3CCC6),
    onPrimary = Color(0xFF000000),
    primaryContainer = Color(0xFF8BA39E),
    onPrimaryContainer = Color(0xFF0A1412),
    primaryFixed = Color(0xFFCFE8E2),
    secondary = Color(0xFFB9C8DB),
    tertiary = Color(0xFFE0C29F),
    error = Color(0xFFFF8A80),
    pdfCanvas = Color(0xFF000000),
)

fun paletteFor(mode: ReaderThemeMode): LuminaPalette = when (mode) {
    ReaderThemeMode.LUMINA -> LuminaDarkPalette
    ReaderThemeMode.SEPIA -> LuminaSepiaPalette
    ReaderThemeMode.PAPER -> LuminaPaperPalette
    ReaderThemeMode.INVERTED -> LuminaInvertedPalette
}

val PlusJakartaSans = FontFamily(
    Font(R.font.plus_jakarta_sans_regular, FontWeight.Normal),
    Font(R.font.plus_jakarta_sans_medium, FontWeight.Medium),
    Font(R.font.plus_jakarta_sans_semibold, FontWeight.SemiBold),
    Font(R.font.plus_jakarta_sans_bold, FontWeight.Bold),
)

val Literata = FontFamily(
    Font(R.font.literata_regular, FontWeight.Normal),
    Font(R.font.literata_italic, FontWeight.Normal, FontStyle.Italic),
)

val NotoSansMono = FontFamily(
    Font(R.font.noto_sans_mono_medium, FontWeight.Medium),
)

val LocalLuminaPalette = staticCompositionLocalOf { LuminaDarkPalette }

@Composable
fun LuminaTheme(mode: ReaderThemeMode, content: @Composable () -> Unit) {
    CompositionLocalProvider(LocalLuminaPalette provides paletteFor(mode)) {
        content()
    }
}

package br.leitor.cover

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.text.Layout
import android.text.StaticLayout
import android.text.TextPaint
import androidx.core.content.res.ResourcesCompat
import br.leitor.R
import java.io.ByteArrayOutputStream
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.sin

data class EditorialPalette(
    val base: Int,
    val rimLight: Int,
    val accent: Int,
    val title: Int,
    val subtitle: Int,
)

enum class CoverMotif {
    ORBITAL_RINGS,
    SOLAR_HORIZON,
    CONSTRUCTIVIST,
    MERIDIAN_ARC,
}

/**
 * Gera capas hardcover editoriais minimalistas (480×720) fiéis à estética do protótipo Stitch
 * (encadernação em linho escuro, vinco de lombada, rim-light, geometria sutil e tipografia Literata).
 */
object EditorialCoverGenerator {
    val PALETTES: List<EditorialPalette> = listOf(
        // 1. Slate & Sage (Project Hail Mary)
        EditorialPalette(
            base = 0xFF1A2226.toInt(),
            rimLight = 0xFF28363C.toInt(),
            accent = 0xFF8BA39E.toInt(),
            title = 0xFFE6EFEA.toInt(),
            subtitle = 0xFFAAB8B4.toInt(),
        ),
        // 2. Obsidian Linen & Warm Sand (Atomic Habits)
        EditorialPalette(
            base = 0xFF1D1A17.toInt(),
            rimLight = 0xFF2E2720.toInt(),
            accent = 0xFFE0C29F.toInt(),
            title = 0xFFF3EDE4.toInt(),
            subtitle = 0xFFC5B9AA.toInt(),
        ),
        // 3. Deep Navy & Mist
        EditorialPalette(
            base = 0xFF151C26.toInt(),
            rimLight = 0xFF222E40.toInt(),
            accent = 0xFFB9C8DB.toInt(),
            title = 0xFFE8EFF8.toInt(),
            subtitle = 0xFFA7B5C7.toInt(),
        ),
        // 4. Constructivist Charcoal & Parchment (1984)
        EditorialPalette(
            base = 0xFF1B1D20.toInt(),
            rimLight = 0xFF2A2E33.toInt(),
            accent = 0xFFC9A98B.toInt(),
            title = 0xFFECEAE6.toInt(),
            subtitle = 0xFFB4B6BA.toInt(),
        ),
        // 5. Deep Forest & Mineral (Klara and the Sun)
        EditorialPalette(
            base = 0xFF141F1C.toInt(),
            rimLight = 0xFF1F322D.toInt(),
            accent = 0xFF97C1B5.toInt(),
            title = 0xFFE4F0EC.toInt(),
            subtitle = 0xFFA8BDB6.toInt(),
        ),
        // 6. Nocturne Plum & Antique Cream
        EditorialPalette(
            base = 0xFF21171B.toInt(),
            rimLight = 0xFF33232A.toInt(),
            accent = 0xFFD6B2A7.toInt(),
            title = 0xFFF2EAE8.toInt(),
            subtitle = 0xFFC2B1AC.toInt(),
        ),
    )

    fun choosePaletteIndex(title: String): Int {
        val h = abs(title.trim().lowercase().hashCode())
        return h % PALETTES.size
    }

    fun chooseMotif(title: String): CoverMotif {
        val h = abs(title.trim().lowercase().hashCode() / 7)
        return CoverMotif.entries[h % CoverMotif.entries.size]
    }

    fun generateBitmap(context: Context, title: String, author: String, width: Int = 480, height: Int = 720): Bitmap {
        val bmp = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bmp)
        val palette = PALETTES[choosePaletteIndex(title)]
        val motif = chooseMotif(title)
        val w = width.toFloat()
        val h = height.toFloat()

        // 1. Base de linho escuro + rim light suave no topo-esquerdo.
        canvas.drawColor(palette.base)
        val rimPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            shader = RadialGradient(
                w * 0.25f,
                h * 0.16f,
                h * 0.85f,
                palette.rimLight,
                palette.base,
                Shader.TileMode.CLAMP,
            )
        }
        canvas.drawRect(0f, 0f, w, h, rimPaint)

        // Vinheta sutil na base.
        val vignette = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            shader = LinearGradient(
                0f,
                h * 0.55f,
                0f,
                h,
                Color.TRANSPARENT,
                0x55000000,
                Shader.TileMode.CLAMP,
            )
        }
        canvas.drawRect(0f, 0f, w, h, vignette)

        // 2. Textura sutil de trama de linho (determinística).
        val grainPaint = Paint().apply {
            color = Color.WHITE
            alpha = 9
            strokeWidth = 1f
        }
        var y = 0f
        while (y < h) {
            canvas.drawLine(0f, y, w, y, grainPaint)
            y += 6f
        }
        grainPaint.alpha = 6
        var x = 0f
        while (x < w) {
            canvas.drawLine(x, 0f, x, h, grainPaint)
            x += 8f
        }

        // 3. Motivo geométrico editorial minimalista.
        drawMotif(canvas, w, h, palette.accent, motif)

        // 4. Vinco vertical da lombada (hardcover binding crease).
        val spineX = w * 0.072f
        val spineDark = Paint().apply {
            shader = LinearGradient(0f, 0f, spineX, 0f, 0x44000000, Color.TRANSPARENT, Shader.TileMode.CLAMP)
        }
        canvas.drawRect(0f, 0f, spineX, h, spineDark)
        val creaseDark = Paint().apply { color = 0x55000000; strokeWidth = 2.5f }
        val creaseLight = Paint().apply { color = 0x1AFFFFFF; strokeWidth = 1.5f }
        canvas.drawLine(spineX, 0f, spineX, h, creaseDark)
        canvas.drawLine(spineX + 2.5f, 0f, spineX + 2.5f, h, creaseLight)

        // 5. Moldura interna gravada (debossed hairline).
        val framePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            color = palette.accent
            alpha = 45
            strokeWidth = 1.5f
        }
        canvas.drawRoundRect(
            RectF(spineX + 22f, 28f, w - 28f, h - 28f),
            6f,
            6f,
            framePaint,
        )

        // 6. Tipografia editorial (Literata + Plus Jakarta Sans).
        val serif = runCatching { ResourcesCompat.getFont(context, R.font.literata_regular) }.getOrNull()
            ?: Typeface.SERIF
        val serifItalic = runCatching { ResourcesCompat.getFont(context, R.font.literata_italic) }.getOrNull()
            ?: Typeface.create(Typeface.SERIF, Typeface.ITALIC)
        val sans = runCatching { ResourcesCompat.getFont(context, R.font.plus_jakarta_sans_semibold) }.getOrNull()
            ?: Typeface.SANS_SERIF

        val contentLeft = spineX + 46f
        val contentWidth = (w - contentLeft - 48f).toInt().coerceAtLeast(120)

        // Etiqueta superior discreta.
        val labelPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            typeface = sans
            textSize = 13f
            color = palette.accent
            alpha = 190
            letterSpacing = 0.22f
        }
        canvas.drawText("LUMINA EDITION", contentLeft, 78f, labelPaint)

        // Título em relevo (StaticLayout multi-linha).
        val cleanTitle = title.trim().ifBlank { "Sem título" }
        val titleSize = when {
            cleanTitle.length <= 16 -> 46f
            cleanTitle.length <= 32 -> 38f
            else -> 32f
        }
        val titlePaint = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
            typeface = serif
            textSize = titleSize
            color = palette.title
            setShadowLayer(4f, 0f, 2f, 0x66000000)
        }
        val titleLayout = StaticLayout.Builder
            .obtain(cleanTitle, 0, cleanTitle.length, titlePaint, contentWidth)
            .setAlignment(Layout.Alignment.ALIGN_NORMAL)
            .setLineSpacing(4f, 1.12f)
            .setMaxLines(4)
            .build()

        canvas.save()
        canvas.translate(contentLeft, 134f)
        titleLayout.draw(canvas)
        canvas.restore()

        // Filete separador abaixo do título.
        val ruleY = (134f + titleLayout.height + 26f).coerceAtMost(h - 170f)
        val rulePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = palette.accent
            alpha = 140
            strokeWidth = 2f
        }
        canvas.drawLine(contentLeft, ruleY, contentLeft + 54f, ruleY, rulePaint)

        // Autor no rodapé em Literata Italic.
        val authorText = author.trim().ifBlank { "Edição em Inglês" }
        val authorPaint = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
            typeface = serifItalic
            textSize = 22f
            color = palette.subtitle
        }
        val authorLayout = StaticLayout.Builder
            .obtain(authorText, 0, authorText.length, authorPaint, contentWidth)
            .setAlignment(Layout.Alignment.ALIGN_NORMAL)
            .setMaxLines(2)
            .build()
        canvas.save()
        canvas.translate(contentLeft, h - 68f - authorLayout.height)
        authorLayout.draw(canvas)
        canvas.restore()

        return bmp
    }

    fun generatePngBytes(context: Context, title: String, author: String): ByteArray {
        val bmp = generateBitmap(context, title, author)
        val out = ByteArrayOutputStream()
        bmp.compress(Bitmap.CompressFormat.PNG, 100, out)
        bmp.recycle()
        return out.toByteArray()
    }

    private fun drawMotif(canvas: Canvas, w: Float, h: Float, accent: Int, motif: CoverMotif) {
        val cx = w * 0.60f
        val cy = h * 0.64f
        when (motif) {
            CoverMotif.ORBITAL_RINGS -> {
                val p = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                    style = Paint.Style.STROKE
                    color = accent
                    strokeWidth = 1.5f
                }
                for ((i, r) in listOf(48f, 84f, 122f, 162f).withIndex()) {
                    p.alpha = 55 - i * 10
                    canvas.drawCircle(cx, cy, r, p)
                }
                val dot = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                    style = Paint.Style.FILL
                    color = accent
                    alpha = 140
                }
                for (k in 0 until 6) {
                    val ang = k * PI / 3.0 + 0.4
                    val rad = if (k % 2 == 0) 84f else 122f
                    canvas.drawCircle(
                        (cx + cos(ang) * rad).toFloat(),
                        (cy + sin(ang) * rad).toFloat(),
                        3.5f,
                        dot,
                    )
                }
            }

            CoverMotif.SOLAR_HORIZON -> {
                val glow = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                    shader = RadialGradient(
                        cx,
                        cy,
                        150f,
                        Color.argb(65, Color.red(accent), Color.green(accent), Color.blue(accent)),
                        Color.TRANSPARENT,
                        Shader.TileMode.CLAMP,
                    )
                }
                canvas.drawCircle(cx, cy, 150f, glow)
                val sun = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                    style = Paint.Style.STROKE
                    color = accent
                    alpha = 90
                    strokeWidth = 2f
                }
                canvas.drawCircle(cx, cy, 62f, sun)
                canvas.drawLine(w * 0.14f, cy + 44f, w * 0.88f, cy + 44f, sun.apply { alpha = 55 })
            }

            CoverMotif.CONSTRUCTIVIST -> {
                val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                    style = Paint.Style.FILL
                    color = accent
                    alpha = 24
                }
                canvas.drawRect(w * 0.42f, h * 0.48f, w * 0.84f, h * 0.78f, fill)
                val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                    style = Paint.Style.STROKE
                    color = accent
                    alpha = 70
                    strokeWidth = 1.6f
                }
                canvas.drawRect(w * 0.24f, h * 0.54f, w * 0.68f, h * 0.82f, stroke)
                canvas.drawLine(w * 0.24f, h * 0.68f, w * 0.84f, h * 0.68f, stroke.apply { alpha = 45 })
            }

            CoverMotif.MERIDIAN_ARC -> {
                val arc = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                    style = Paint.Style.STROKE
                    color = accent
                    alpha = 65
                    strokeWidth = 1.6f
                }
                canvas.drawArc(RectF(cx - 140f, cy - 140f, cx + 140f, cy + 140f), 195f, 150f, false, arc)
                canvas.drawArc(RectF(cx - 95f, cy - 95f, cx + 95f, cy + 95f), 210f, 120f, false, arc.apply { alpha = 40 })
                canvas.drawLine(cx, cy - 155f, cx, cy + 90f, arc.apply { alpha = 35 })
                val star = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = accent; alpha = 180 }
                canvas.drawCircle(cx, cy - 95f, 4.5f, star)
            }
        }
    }
}

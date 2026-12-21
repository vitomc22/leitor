package br.leitor.ui.screens

import android.util.Log
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionOnScreen
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import br.leitor.audio.PronunciationSpeaker
import br.leitor.engine.EditorialPageDto
import br.leitor.engine.PdfPageMeta
import br.leitor.engine.RectFDto
import br.leitor.engine.SegmentDto
import br.leitor.engine.WordCardDto
import br.leitor.ui.ReaderPrefs
import br.leitor.ui.ReaderUiState
import br.leitor.ui.components.LuminaIcons
import br.leitor.ui.theme.Literata
import br.leitor.ui.theme.LocalLuminaPalette
import br.leitor.ui.theme.NotoSansMono
import br.leitor.ui.theme.PlusJakartaSans
import br.leitor.ui.theme.ReaderThemeMode
import kotlinx.coroutines.delay
import kotlin.math.abs

@Composable
fun ReaderScreen(
    reader: ReaderUiState,
    prefs: ReaderPrefs,
    speaker: PronunciationSpeaker,
    onBackToLibrary: () -> Unit,
    onGoToPage: (Int, Int) -> Unit,
    onSetViewMode: (String) -> Unit,
    onViewportWidthPx: (Int) -> Unit,
    onWordTap: (segmentId: Long, word: String, phrase: String, span: RectFDto?) -> Unit,
    onDismissWord: () -> Unit,
    onSaveWord: () -> Unit,
    onRequestOcr: () -> Unit,
    onCycleTheme: () -> Unit,
    onUpdatePrefs: ((ReaderPrefs) -> ReaderPrefs) -> Unit,
) {
    val p = LocalLuminaPalette.current
    val book = reader.book ?: return
    val speaking by speaker.speaking.collectAsState()
    val ttsRate by speaker.rate.collectAsState()

    var hudVisible by remember { mutableStateOf(false) }
    var typoSheetOpen by remember { mutableStateOf(false) }
    var pageToastVisible by remember { mutableStateOf(false) }
    var swipeDragPx by remember { mutableFloatStateOf(0f) }

    // Toast efêmero de virada de página (como no protótipo Stitch).
    LaunchedEffect(reader.page) {
        if (reader.pageTurnDirection != 0) {
            pageToastVisible = true
            delay(1700)
            pageToastVisible = false
        }
    }

    // Auto-ocultar HUD após 5s sem interação (exceto se o painel Aa estiver aberto).
    LaunchedEffect(hudVisible, typoSheetOpen) {
        if (hudVisible && !typoSheetOpen) {
            delay(5000)
            hudVisible = false
        }
    }

    val totalPages = book.pageCount.coerceAtLeast(1)
    val progressFrac = ((reader.page + 1).toFloat() / totalPages.toFloat()).coerceIn(0f, 1f)
    val progressPct = (progressFrac * 100f).toInt()

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(if (reader.viewMode == "pdf") p.pdfCanvas else p.surface)
            .pointerInput(reader.page, totalPages) {
                detectHorizontalDragGestures(
                    onDragEnd = {
                        val dx = swipeDragPx
                        swipeDragPx = 0f
                        if (dx < -72f && reader.page < totalPages - 1) {
                            onGoToPage(reader.page + 1, 1)
                        } else if (dx > 72f && reader.page > 0) {
                            onGoToPage(reader.page - 1, -1)
                        }
                    },
                    onDragCancel = { swipeDragPx = 0f },
                    onHorizontalDrag = { _, dragAmount ->
                        swipeDragPx += dragAmount
                    },
                )
            },
    ) {
        // 1. Conteúdo principal da página com transição suave de virada.
        AnimatedContent(
            targetState = reader.page,
            transitionSpec = {
                val dir = if (targetState >= initialState) 1 else -1
                (fadeIn(tween(260)) + slideInHorizontally(tween(280)) { it / 14 * dir }) togetherWith
                    (fadeOut(tween(180)) + slideOutHorizontally(tween(200)) { -it / 14 * dir })
            },
            label = "pageTurn",
            modifier = Modifier.fillMaxSize(),
        ) { _ ->
            if (reader.viewMode == "pdf") {
                PdfPageCanvas(
                    bitmap = reader.pdfBitmap,
                    meta = reader.pdfMeta,
                    page = reader.page,
                    activeSpan = reader.activeWordSpan,
                    onViewportWidthPx = onViewportWidthPx,
                    onWordTap = onWordTap,
                    onBackgroundTap = {
                        if (reader.activeWord != null) {
                            onDismissWord()
                        } else {
                            hudVisible = !hudVisible
                            typoSheetOpen = false
                        }
                    },
                    onPrevPage = { if (reader.page > 0) onGoToPage(reader.page - 1, -1) },
                    onNextPage = { if (reader.page < totalPages - 1) onGoToPage(reader.page + 1, 1) },
                )
            } else {
                EditorialPageCanvas(
                    title = book.title,
                    author = book.author,
                    page = reader.page,
                    editorial = reader.editorial,
                    showPortuguese = reader.viewMode == "editorial_pt",
                    prefs = prefs,
                    activeWord = reader.activeWord?.word,
                    onWordTap = { segId, w -> onWordTap(segId, w, "", null) },
                    onBackgroundTap = {
                        if (reader.activeWord != null) {
                            onDismissWord()
                        } else {
                            hudVisible = !hudVisible
                            typoSheetOpen = false
                        }
                    },
                    onRequestOcr = onRequestOcr,
                )
            }
        }

        // 2. Linha ambiental de progresso no topo (2dp).
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(2.dp)
                .align(Alignment.TopCenter)
                .background(p.surfaceHigh.copy(alpha = 0.4f)),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxHeight()
                    .fillMaxWidth(progressFrac)
                    .background(p.primary.copy(alpha = 0.55f)),
            )
        }

        // 3. Feedback lateral sutil durante swipe horizontal.
        if (abs(swipeDragPx) > 28f) {
            val isNext = swipeDragPx < 0f
            Box(
                modifier = Modifier
                    .align(if (isNext) Alignment.CenterEnd else Alignment.CenterStart)
                    .padding(horizontal = 16.dp)
                    .clip(RoundedCornerShape(999.dp))
                    .background(p.surfaceContainer.copy(alpha = 0.9f))
                    .border(1.dp, p.outlineVariant.copy(alpha = 0.35f), RoundedCornerShape(999.dp))
                    .padding(horizontal = 12.dp, vertical = 6.dp),
            ) {
                Text(
                    text = if (isNext) "Próx. ›" else "‹ Ant.",
                    fontFamily = NotoSansMono,
                    fontSize = 11.sp,
                    color = p.onSurface,
                )
            }
        }

        // 4. Botão flutuante discreto no canto inferior direito para alternar HUD.
        if (!hudVisible && reader.activeWord == null) {
            Box(
                modifier = Modifier
                    .align(Alignment.BottomEnd)
                    .padding(18.dp)
                    .size(38.dp)
                    .clip(CircleShape)
                    .background(p.surfaceLow.copy(alpha = 0.72f))
                    .border(1.dp, p.outlineVariant.copy(alpha = 0.28f), CircleShape)
                    .clickable { hudVisible = true },
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = LuminaIcons.Menu,
                    contentDescription = "Controles",
                    tint = p.onSurfaceVariant,
                    modifier = Modifier.size(18.dp),
                )
            }
        }

        // 5. Toast efêmero de virada de página.
        AnimatedVisibility(
            visible = pageToastVisible && !hudVisible,
            enter = fadeIn() + slideInVertically { it / 2 },
            exit = fadeOut() + slideOutVertically { it / 2 },
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .padding(bottom = 28.dp),
        ) {
            Row(
                modifier = Modifier
                    .clip(RoundedCornerShape(999.dp))
                    .background(p.surfaceHigh.copy(alpha = 0.92f))
                    .border(1.dp, p.outlineVariant.copy(alpha = 0.35f), RoundedCornerShape(999.dp))
                    .padding(horizontal = 16.dp, vertical = 7.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(
                    imageVector = LuminaIcons.Book,
                    contentDescription = null,
                    tint = p.primary,
                    modifier = Modifier.size(15.dp),
                )
                Text(
                    text = "Pág. ${reader.page + 1} de $totalPages",
                    fontFamily = NotoSansMono,
                    fontSize = 12.sp,
                    color = p.onSurface,
                )
            }
        }

        // 6. Top Floating HUD (Vanishing UI)
        AnimatedVisibility(
            visible = hudVisible,
            enter = fadeIn(tween(220)) + slideInVertically(tween(240)) { -it / 2 },
            exit = fadeOut(tween(180)) + slideOutVertically(tween(200)) { -it / 2 },
            modifier = Modifier
                .align(Alignment.TopCenter)
                .padding(top = 14.dp, start = 16.dp, end = 16.dp),
        ) {
            Column(
                modifier = Modifier.widthIn(max = 960.dp).fillMaxWidth(),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(16.dp))
                        .background(p.surfaceContainer.copy(alpha = 0.95f))
                        .border(1.dp, p.outlineVariant.copy(alpha = 0.35f), RoundedCornerShape(16.dp))
                        .padding(horizontal = 14.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Row(
                        modifier = Modifier.weight(1f),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Row(
                            modifier = Modifier
                                .clip(RoundedCornerShape(8.dp))
                                .background(p.surfaceLow)
                                .border(1.dp, p.outlineVariant.copy(alpha = 0.25f), RoundedCornerShape(8.dp))
                                .clickable(onClick = onBackToLibrary)
                                .padding(horizontal = 10.dp, vertical = 7.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Icon(
                                imageVector = LuminaIcons.ArrowBack,
                                contentDescription = "Voltar à Biblioteca",
                                tint = p.onSurfaceVariant,
                                modifier = Modifier.size(16.dp),
                            )
                            Text(
                                text = "Biblioteca",
                                fontFamily = PlusJakartaSans,
                                fontWeight = FontWeight.SemiBold,
                                fontSize = 12.sp,
                                color = p.onSurface,
                            )
                        }

                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = book.title,
                                fontFamily = PlusJakartaSans,
                                fontWeight = FontWeight.Medium,
                                fontSize = 15.sp,
                                color = p.onSurface,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = "Pág. ${reader.page + 1} de $totalPages ($progressPct%)",
                                fontFamily = NotoSansMono,
                                fontSize = 11.sp,
                                color = p.primary,
                            )
                        }
                    }

                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                        modifier = Modifier
                            .clip(RoundedCornerShape(10.dp))
                            .background(p.surfaceLow)
                            .padding(4.dp),
                    ) {
                        ModeChip("PDF", reader.viewMode == "pdf") { onSetViewMode("pdf") }
                        ModeChip("EN", reader.viewMode == "editorial_en") { onSetViewMode("editorial_en") }
                        ModeChip("PT", reader.viewMode == "editorial_pt") { onSetViewMode("editorial_pt") }

                        Box(
                            modifier = Modifier
                                .clip(RoundedCornerShape(6.dp))
                                .background(if (typoSheetOpen) p.surfaceHigh else Color.Transparent)
                                .clickable { typoSheetOpen = !typoSheetOpen }
                                .padding(horizontal = 9.dp, vertical = 6.dp),
                        ) {
                            Text(
                                text = "Aa",
                                fontFamily = Literata,
                                fontWeight = FontWeight.SemiBold,
                                fontSize = 14.sp,
                                color = if (typoSheetOpen) p.primary else p.onSurfaceVariant,
                            )
                        }

                        Box(
                            modifier = Modifier
                                .size(32.dp)
                                .clip(RoundedCornerShape(6.dp))
                                .clickable(onClick = onCycleTheme),
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(
                                imageVector = if (p.isDark) LuminaIcons.Moon else LuminaIcons.Sun,
                                contentDescription = "Tema",
                                tint = p.tertiary,
                                modifier = Modifier.size(18.dp),
                            )
                        }
                    }
                }

                // Painel compacto Aa (Tipografia / PDF fx / OCR)
                AnimatedVisibility(visible = typoSheetOpen) {
                    TypographyPanel(
                        prefs = prefs,
                        isPdfMode = reader.viewMode == "pdf",
                        needsOcr = reader.pdfMeta?.needsOcr == true || reader.editorial?.needsOcr == true,
                        onUpdatePrefs = onUpdatePrefs,
                        onRequestOcr = {
                            typoSheetOpen = false
                            onRequestOcr()
                        },
                    )
                }
            }
        }

        // 7. Bottom Floating HUD (Scrubber + Narração TTS offline)
        AnimatedVisibility(
            visible = hudVisible && reader.activeWord == null,
            enter = fadeIn(tween(220)) + slideInVertically(tween(240)) { it / 2 },
            exit = fadeOut(tween(180)) + slideOutVertically(tween(200)) { it / 2 },
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .padding(bottom = 18.dp, start = 16.dp, end = 16.dp),
        ) {
            Row(
                modifier = Modifier
                    .widthIn(max = 760.dp)
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(16.dp))
                    .background(p.surfaceContainer.copy(alpha = 0.96f))
                    .border(1.dp, p.outlineVariant.copy(alpha = 0.35f), RoundedCornerShape(16.dp))
                    .padding(horizontal = 16.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                // Play/Pause narração TTS da página atual
                Box(
                    modifier = Modifier
                        .size(34.dp)
                        .clip(CircleShape)
                        .background(p.primary)
                        .clickable {
                            if (speaking) {
                                speaker.stop()
                            } else {
                                val text = buildPageNarrationText(reader)
                                if (text.isNotBlank()) speaker.speak(text)
                            }
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = if (speaking) LuminaIcons.Pause else LuminaIcons.Play,
                        contentDescription = "Narrar página",
                        tint = p.onPrimary,
                        modifier = Modifier.size(18.dp),
                    )
                }

                // Botão velocidade TTS
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(6.dp))
                        .background(p.surfaceLowest)
                        .clickable { speaker.cycleRate() }
                        .padding(horizontal = 8.dp, vertical = 5.dp),
                ) {
                    Text(
                        text = "${"%.1f".format(ttsRate)}x",
                        fontFamily = NotoSansMono,
                        fontSize = 11.sp,
                        color = p.onSurface,
                    )
                }

                // Anterior
                Box(
                    modifier = Modifier
                        .size(32.dp)
                        .clip(RoundedCornerShape(6.dp))
                        .clickable(enabled = reader.page > 0) { onGoToPage(reader.page - 1, -1) },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = LuminaIcons.ChevronLeft,
                        contentDescription = "Anterior",
                        tint = if (reader.page > 0) p.onSurface else p.outlineVariant,
                        modifier = Modifier.size(20.dp),
                    )
                }

                // Scrubber de página
                Slider(
                    value = reader.page.toFloat(),
                    onValueChange = { onGoToPage(it.toInt(), if (it.toInt() >= reader.page) 1 else -1) },
                    valueRange = 0f..(totalPages - 1).coerceAtLeast(0).toFloat(),
                    modifier = Modifier.weight(1f),
                    colors = SliderDefaults.colors(
                        thumbColor = p.primary,
                        activeTrackColor = p.primary,
                        inactiveTrackColor = p.surfaceLowest,
                    ),
                )

                // Próxima
                Box(
                    modifier = Modifier
                        .size(32.dp)
                        .clip(RoundedCornerShape(6.dp))
                        .clickable(enabled = reader.page < totalPages - 1) { onGoToPage(reader.page + 1, 1) },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = LuminaIcons.ChevronRight,
                        contentDescription = "Próxima",
                        tint = if (reader.page < totalPages - 1) p.onSurface else p.outlineVariant,
                        modifier = Modifier.size(20.dp),
                    )
                }
            }
        }

        // 8. Popover Interativo de Palavra & Tradução (Word HUD Popover)
        AnimatedVisibility(
            visible = reader.activeWord != null,
            enter = fadeIn(tween(180)) + slideInVertically(tween(200)) { -it / 4 },
            exit = fadeOut(tween(140)),
            modifier = Modifier
                .align(Alignment.TopCenter)
                .padding(top = 20.dp, start = 16.dp, end = 16.dp),
        ) {
            reader.activeWord?.let { card ->
                WordPopoverCard(
                    card = card,
                    speaking = speaking,
                    onSpeak = { speaker.speak(card.word) },
                    onSave = onSaveWord,
                    onDismiss = onDismissWord,
                )
            }
        }
    }
}

@Composable
private fun PdfPageCanvas(
    bitmap: ImageBitmap?,
    meta: PdfPageMeta?,
    page: Int,
    activeSpan: RectFDto?,
    onViewportWidthPx: (Int) -> Unit,
    onWordTap: (Long, String, String, RectFDto?) -> Unit,
    onBackgroundTap: () -> Unit,
    onPrevPage: () -> Unit,
    onNextPage: () -> Unit,
) {
    val p = LocalLuminaPalette.current
    var boxSize by remember { mutableStateOf(IntSize.Zero) }
    var screenOrigin by remember { mutableStateOf(Offset.Zero) }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .onGloballyPositioned { coords ->
                boxSize = coords.size
                screenOrigin = coords.positionOnScreen()
                if (coords.size.width > 0) {
                    onViewportWidthPx(coords.size.width)
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        if (bitmap == null || meta == null) {
            Text(
                text = "Carregando página…",
                fontFamily = PlusJakartaSans,
                fontSize = 14.sp,
                color = p.outline,
            )
            return@Box
        }

        val cw = boxSize.width.toFloat().coerceAtLeast(1f)
        val ch = boxSize.height.toFloat().coerceAtLeast(1f)
        val crop = meta.crop
        val cropW = crop.width.coerceAtLeast(1f)
        val cropH = crop.height.coerceAtLeast(1f)
        val scalePxPerPt = minOf(cw / cropW, ch / cropH)
        val drawW = cropW * scalePxPerPt
        val drawH = cropH * scalePxPerPt
        val panX = (cw - drawW) / 2f
        val panY = (ch - drawH) / 2f

        // Loga geometria exata em pixels físicos para validação de toque e tools/device-smoke.sh.
        LaunchedEffect(page, meta, boxSize, screenOrigin) {
            if (boxSize.width > 0 && boxSize.height > 0) {
                Log.i(
                    "leitor",
                    "VIEW page=$page crop=${crop.x0},${crop.y0},${crop.x1},${crop.y1} " +
                        "scale=$scalePxPerPt pan=$panX,$panY origin=${screenOrigin.x},${screenOrigin.y} dpr=1.000",
                )
            }
        }

        val density = LocalDensity.current
        Box(
            modifier = Modifier
                .fillMaxSize()
                .pointerInput(meta, scalePxPerPt, panX, panY) {
                    detectTapGestures(
                        onTap = { tap ->
                            val pdfX = (tap.x - panX) / scalePxPerPt + crop.x0
                            val pdfY = (tap.y - panY) / scalePxPerPt + crop.y0
                            val snapPt = (24f / scalePxPerPt).coerceAtLeast(8f)
                            val hit = hitTestWord(meta.segments, pdfX, pdfY, snapPt)
                            if (hit != null) {
                                onWordTap(hit.first.id, hit.second, "", hit.third)
                            } else if (tap.x < cw * 0.14f) {
                                onPrevPage()
                            } else if (tap.x > cw * 0.86f) {
                                onNextPage()
                            } else {
                                onBackgroundTap()
                            }
                        },
                        onLongPress = { tap ->
                            val pdfX = (tap.x - panX) / scalePxPerPt + crop.x0
                            val pdfY = (tap.y - panY) / scalePxPerPt + crop.y0
                            val snapPt = (28f / scalePxPerPt).coerceAtLeast(10f)
                            val hit = hitTestWord(meta.segments, pdfX, pdfY, snapPt)
                            if (hit != null) {
                                // Toque longo traduz a frase inteira do segmento.
                                onWordTap(hit.first.id, hit.second, hit.first.textEn, hit.first.bbox)
                            }
                        },
                    )
                },
        ) {
            val wDp = with(density) { drawW.toDp() }
            val hDp = with(density) { drawH.toDp() }
            Image(
                bitmap = bitmap,
                contentDescription = "Página ${page + 1}",
                contentScale = ContentScale.FillBounds,
                modifier = Modifier
                    .align(Alignment.Center)
                    .size(wDp, hDp),
            )

            // Sobreposição de palavras salvas (sublinhado pontilhado) e palavra selecionada.
            Canvas(modifier = Modifier.fillMaxSize()) {
                val dash = PathEffect.dashPathEffect(floatArrayOf(5f, 5f))
                if (meta.savedWords.isNotEmpty()) {
                    for (seg in meta.segments) {
                        for (sp in seg.spans) {
                            val w = extractSpanText(seg.textEn, sp.start, sp.end).lowercase()
                                .trim { !it.isLetterOrDigit() }
                            if (w in meta.savedWords) {
                                val x0 = (sp.x0 - crop.x0) * scalePxPerPt + panX
                                val x1 = (sp.x1 - crop.x0) * scalePxPerPt + panX
                                val y = (sp.y1 - crop.y0) * scalePxPerPt + panY + 2f
                                drawLine(
                                    color = p.primary.copy(alpha = 0.55f),
                                    start = Offset(x0, y),
                                    end = Offset(x1, y),
                                    strokeWidth = 2f,
                                    pathEffect = dash,
                                )
                            }
                        }
                    }
                }
                if (activeSpan != null) {
                    val x0 = (activeSpan.x0 - crop.x0) * scalePxPerPt + panX - 3f
                    val y0 = (activeSpan.y0 - crop.y0) * scalePxPerPt + panY - 2f
                    val rw = activeSpan.width * scalePxPerPt + 6f
                    val rh = activeSpan.height * scalePxPerPt + 4f
                    drawRoundRect(
                        color = p.primaryContainer.copy(alpha = 0.28f),
                        topLeft = Offset(x0, y0),
                        size = Size(rw, rh),
                        cornerRadius = CornerRadius(6f, 6f),
                    )
                    drawRoundRect(
                        color = p.primary.copy(alpha = 0.7f),
                        topLeft = Offset(x0, y0),
                        size = Size(rw, rh),
                        cornerRadius = CornerRadius(6f, 6f),
                        style = Stroke(width = 1.5f),
                    )
                }
            }
        }
    }
}

@Composable
private fun EditorialPageCanvas(
    title: String,
    author: String,
    page: Int,
    editorial: EditorialPageDto?,
    showPortuguese: Boolean,
    prefs: ReaderPrefs,
    activeWord: String?,
    onWordTap: (Long, String) -> Unit,
    onBackgroundTap: () -> Unit,
    onRequestOcr: () -> Unit,
) {
    val p = LocalLuminaPalette.current
    BoxWithConstraints(
        modifier = Modifier
            .fillMaxSize()
            .pointerInput(Unit) { detectTapGestures(onTap = { onBackgroundTap() }) },
    ) {
        val useTwoCols = prefs.twoColumnsLandscape && maxWidth >= 820.dp
        val scroll = rememberScrollState()

        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(scroll)
                .padding(horizontal = if (useTwoCols) 56.dp else 28.dp, vertical = 44.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Column(
                modifier = Modifier.widthIn(max = if (useTwoCols) 980.dp else 680.dp).fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(24.dp),
            ) {
                // Cabeçalho editorial discreto (igual ao protótipo Stitch).
                Column(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Text(
                        text = if (showPortuguese) "TRADUÇÃO EDITORIAL" else "LEITURA IMERSIVA",
                        fontFamily = NotoSansMono,
                        fontSize = 10.sp,
                        letterSpacing = 2.4.sp,
                        color = p.outline.copy(alpha = 0.7f),
                    )
                    Box(Modifier.width(24.dp).height(1.dp).background(p.outlineVariant.copy(alpha = 0.5f)))
                    Text(
                        text = if (author.isNotBlank()) "$title — $author" else title,
                        fontFamily = Literata,
                        fontStyle = FontStyle.Italic,
                        fontSize = 12.sp,
                        color = p.outline.copy(alpha = 0.8f),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }

                if (editorial == null) {
                    Text(
                        text = "Preparando texto da página…",
                        fontFamily = PlusJakartaSans,
                        fontSize = 14.sp,
                        color = p.outline,
                    )
                } else if (editorial.needsOcr) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(12.dp))
                            .background(p.surfaceLow)
                            .padding(28.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Text(
                            text = "Esta página parece escaneada (sem texto selecionável).",
                            fontFamily = PlusJakartaSans,
                            fontSize = 15.sp,
                            color = p.onSurface,
                        )
                        Box(
                            modifier = Modifier
                                .clip(RoundedCornerShape(8.dp))
                                .background(p.primaryContainer)
                                .clickable(onClick = onRequestOcr)
                                .padding(horizontal = 18.dp, vertical = 10.dp),
                        ) {
                            Text(
                                text = "Executar OCR offline nesta página",
                                fontFamily = PlusJakartaSans,
                                fontWeight = FontWeight.Medium,
                                fontSize = 13.sp,
                                color = p.onPrimaryContainer,
                            )
                        }
                    }
                } else {
                    val textParas = editorial.paragraphs.filter { para ->
                        para.segments.any { it.kind == "text" && it.textEn.isNotBlank() }
                    }
                    if (useTwoCols && textParas.size >= 2) {
                        val splitAt = (textParas.size + 1) / 2
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(48.dp),
                        ) {
                            Column(
                                modifier = Modifier.weight(1f),
                                verticalArrangement = Arrangement.spacedBy(20.dp),
                            ) {
                                textParas.take(splitAt).forEach { para ->
                                    EditorialParagraphBlock(
                                        segments = para.segments,
                                        showPortuguese = showPortuguese,
                                        savedWords = editorial.savedWords,
                                        activeWord = activeWord,
                                        fontSizeSp = prefs.fontSizeSp,
                                        onWordTap = onWordTap,
                                    )
                                }
                            }
                            Column(
                                modifier = Modifier.weight(1f),
                                verticalArrangement = Arrangement.spacedBy(20.dp),
                            ) {
                                textParas.drop(splitAt).forEach { para ->
                                    EditorialParagraphBlock(
                                        segments = para.segments,
                                        showPortuguese = showPortuguese,
                                        savedWords = editorial.savedWords,
                                        activeWord = activeWord,
                                        fontSizeSp = prefs.fontSizeSp,
                                        onWordTap = onWordTap,
                                    )
                                }
                            }
                        }
                    } else {
                        Column(verticalArrangement = Arrangement.spacedBy(20.dp)) {
                            textParas.forEach { para ->
                                EditorialParagraphBlock(
                                    segments = para.segments,
                                    showPortuguese = showPortuguese,
                                    savedWords = editorial.savedWords,
                                    activeWord = activeWord,
                                    fontSizeSp = prefs.fontSizeSp,
                                    onWordTap = onWordTap,
                                )
                            }
                        }
                    }
                }

                // Rodapé fólio editorial (— 43 —)
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(top = 20.dp)
                        .border(0.dp, Color.Transparent),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = title.take(28),
                        fontFamily = NotoSansMono,
                        fontSize = 11.sp,
                        color = p.outlineVariant,
                    )
                    Text(
                        text = "— ${page + 1} —",
                        fontFamily = NotoSansMono,
                        fontSize = 11.sp,
                        color = p.outline,
                    )
                    Text(
                        text = "Lumina",
                        fontFamily = NotoSansMono,
                        fontSize = 11.sp,
                        color = p.outlineVariant,
                    )
                }
            }
        }
    }
}

@Composable
private fun EditorialParagraphBlock(
    segments: List<SegmentDto>,
    showPortuguese: Boolean,
    savedWords: Set<String>,
    activeWord: String?,
    fontSizeSp: Int,
    onWordTap: (Long, String) -> Unit,
) {
    val p = LocalLuminaPalette.current
    val textSegs = segments.filter { it.kind == "text" }
    if (textSegs.isEmpty()) return

    val annotated = remember(textSegs, showPortuguese, savedWords, activeWord, p) {
        buildAnnotatedString {
            textSegs.forEachIndexed { segIdx, seg ->
                if (segIdx > 0) append(" ")
                val txt = if (showPortuguese) seg.textPt ?: seg.textEn else seg.textEn
                if (showPortuguese) {
                    append(txt)
                } else {
                    val regex = Regex("[A-Za-z][A-Za-z'’-]*|[^A-Za-z]+")
                    regex.findAll(txt).forEach { m ->
                        val token = m.value
                        val start = length
                        append(token)
                        val end = length
                        if (token.first().isLetter()) {
                            val low = token.lowercase()
                            addStringAnnotation("WORD", "${seg.id}|$token", start, end)
                            if (activeWord != null && low == activeWord.lowercase()) {
                                addStyle(
                                    SpanStyle(
                                        background = p.primaryContainer.copy(alpha = 0.25f),
                                        color = p.primaryFixed,
                                    ),
                                    start,
                                    end,
                                )
                            } else if (low in savedWords) {
                                addStyle(
                                    SpanStyle(
                                        textDecoration = TextDecoration.Underline,
                                        color = p.primary,
                                    ),
                                    start,
                                    end,
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    var layoutResult by remember { mutableStateOf<TextLayoutResult?>(null) }
    Text(
        text = annotated,
        fontFamily = Literata,
        fontSize = fontSizeSp.sp,
        lineHeight = (fontSizeSp * 1.85f).sp,
        color = p.onSurface.copy(alpha = 0.92f),
        onTextLayout = { layoutResult = it },
        modifier = Modifier
            .fillMaxWidth()
            .pointerInput(annotated) {
                detectTapGestures { offset ->
                    val lr = layoutResult ?: return@detectTapGestures
                    val pos = lr.getOffsetForPosition(offset)
                    val ann = annotated.getStringAnnotations("WORD", pos, pos).firstOrNull()
                    if (ann != null) {
                        val parts = ann.item.split("|", limit = 2)
                        val segId = parts[0].toLongOrNull() ?: 0L
                        val word = parts.getOrNull(1).orEmpty()
                        if (word.isNotBlank()) onWordTap(segId, word)
                    }
                }
            },
    )
}

@Composable
private fun WordPopoverCard(
    card: WordCardDto,
    speaking: Boolean,
    onSpeak: () -> Unit,
    onSave: () -> Unit,
    onDismiss: () -> Unit,
) {
    val p = LocalLuminaPalette.current
    var showExamples by remember(card.word) { mutableStateOf(false) }

    Column(
        modifier = Modifier
            .widthIn(max = 760.dp)
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .background(p.surfaceContainer.copy(alpha = 0.97f))
            .border(1.dp, p.primary.copy(alpha = 0.28f), RoundedCornerShape(16.dp))
            .padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // Cabeçalho: palavra + pronúncia + classe gramatical + fechar
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Row(
                modifier = Modifier.weight(1f),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text(
                    text = card.word,
                    fontFamily = PlusJakartaSans,
                    fontWeight = FontWeight.SemiBold,
                    fontSize = 26.sp,
                    color = p.onSurface,
                )
                Box(
                    modifier = Modifier
                        .size(32.dp)
                        .clip(CircleShape)
                        .background(p.surfaceHigh)
                        .clickable(onClick = onSpeak),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = if (speaking) LuminaIcons.GraphicEq else LuminaIcons.VolumeUp,
                        contentDescription = "Ouvir pronúncia",
                        tint = p.primary,
                        modifier = Modifier.size(18.dp),
                    )
                }
                if (card.posLine.isNotBlank()) {
                    Text(
                        text = card.posLine,
                        fontFamily = NotoSansMono,
                        fontSize = 11.sp,
                        color = p.tertiary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            Box(
                modifier = Modifier
                    .size(32.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .clickable(onClick = onDismiss),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = LuminaIcons.Close,
                    contentDescription = "Fechar",
                    tint = p.onSurfaceVariant,
                    modifier = Modifier.size(18.dp),
                )
            }
        }

        // Traduções & Definição
        if (card.translations.isNotBlank()) {
            Text(
                text = card.translations,
                fontFamily = PlusJakartaSans,
                fontWeight = FontWeight.Medium,
                fontSize = 18.sp,
                color = p.primary,
            )
        }
        if (card.definition.isNotBlank()) {
            Text(
                text = card.definition,
                fontFamily = PlusJakartaSans,
                fontSize = 14.sp,
                lineHeight = 20.sp,
                color = p.onSurfaceVariant,
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
            )
        }

        // Contexto no Parágrafo (tradução EN→PT da frase atual via Bergamot)
        if (card.contextPt.isNotBlank()) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(10.dp))
                    .background(p.surfaceLow)
                    .border(1.dp, p.outlineVariant.copy(alpha = 0.2f), RoundedCornerShape(10.dp))
                    .padding(12.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    text = "CONTEXTO NO PARÁGRAFO",
                    fontFamily = PlusJakartaSans,
                    fontWeight = FontWeight.SemiBold,
                    fontSize = 10.sp,
                    letterSpacing = 1.2.sp,
                    color = p.primary,
                )
                Text(
                    text = card.contextPt,
                    fontFamily = Literata,
                    fontSize = 15.sp,
                    lineHeight = 22.sp,
                    color = p.onSurfaceVariant,
                )
            }
        }

        // Exemplos expansíveis
        if (showExamples && (card.examples.isNotEmpty() || card.occurrences.isNotEmpty())) {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                (card.examples.take(2) + card.occurrences.take(2)).forEach { (en, pt) ->
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(8.dp))
                            .background(p.surfaceLowest)
                            .padding(10.dp),
                    ) {
                        Text(text = en, fontFamily = Literata, fontStyle = FontStyle.Italic, fontSize = 13.sp, color = p.onSurface)
                        Text(text = pt, fontFamily = PlusJakartaSans, fontSize = 12.sp, color = p.onSurfaceVariant)
                    }
                }
            }
        }

        // Ações rápidas
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val saved = card.savedId != null
            Row(
                modifier = Modifier
                    .clip(RoundedCornerShape(8.dp))
                    .background(if (saved) p.surfaceBright else p.primary)
                    .clickable(enabled = !saved, onClick = onSave)
                    .padding(horizontal = 14.dp, vertical = 9.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Icon(
                    imageVector = if (saved) LuminaIcons.BookmarkAdded else LuminaIcons.BookmarkAdd,
                    contentDescription = null,
                    tint = if (saved) p.tertiary else p.onPrimary,
                    modifier = Modifier.size(16.dp),
                )
                Text(
                    text = if (saved) "Flashcard Salvo ✓" else "Salvar Flashcard (SRS)",
                    fontFamily = PlusJakartaSans,
                    fontWeight = FontWeight.SemiBold,
                    fontSize = 13.sp,
                    color = if (saved) p.tertiary else p.onPrimary,
                )
            }

            if (card.examples.isNotEmpty() || card.occurrences.isNotEmpty()) {
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(8.dp))
                        .background(p.surfaceHigh)
                        .clickable { showExamples = !showExamples }
                        .padding(horizontal = 12.dp, vertical = 9.dp),
                ) {
                    Text(
                        text = if (showExamples) "Ocultar exemplos" else "Exemplos",
                        fontFamily = PlusJakartaSans,
                        fontWeight = FontWeight.Medium,
                        fontSize = 13.sp,
                        color = p.onSurfaceVariant,
                    )
                }
            }
        }
    }
}

@Composable
private fun TypographyPanel(
    prefs: ReaderPrefs,
    isPdfMode: Boolean,
    needsOcr: Boolean,
    onUpdatePrefs: ((ReaderPrefs) -> ReaderPrefs) -> Unit,
    onRequestOcr: () -> Unit,
) {
    val p = LocalLuminaPalette.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(p.surfaceContainer.copy(alpha = 0.97f))
            .border(1.dp, p.outlineVariant.copy(alpha = 0.35f), RoundedCornerShape(14.dp))
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // Temas
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            ReaderThemeMode.entries.forEach { t ->
                ModeChip(t.label, prefs.theme == t) { onUpdatePrefs { it.copy(theme = t) } }
            }
        }

        if (isPdfMode) {
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                ModeChip("Contraste +", prefs.contrast > 0) {
                    onUpdatePrefs { it.copy(contrast = (it.contrast + 1) % 3) }
                }
                ModeChip("Engrossar", prefs.thicken) {
                    onUpdatePrefs { it.copy(thicken = !it.thicken) }
                }
                ModeChip("Cortar margens", prefs.autoCrop) {
                    onUpdatePrefs { it.copy(autoCrop = !it.autoCrop) }
                }
                if (needsOcr) {
                    ModeChip("OCR página", false, onRequestOcr)
                }
            }
        } else {
            Row(
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                ModeChip("A-", false) {
                    onUpdatePrefs { it.copy(fontSizeSp = (it.fontSizeSp - 2).coerceAtLeast(14)) }
                }
                Text(
                    text = "${prefs.fontSizeSp}sp",
                    fontFamily = NotoSansMono,
                    fontSize = 12.sp,
                    color = p.onSurface,
                )
                ModeChip("A+", false) {
                    onUpdatePrefs { it.copy(fontSizeSp = (it.fontSizeSp + 2).coerceAtMost(28)) }
                }
                ModeChip("2 colunas", prefs.twoColumnsLandscape) {
                    onUpdatePrefs { it.copy(twoColumnsLandscape = !it.twoColumnsLandscape) }
                }
            }
        }
    }
}

@Composable
private fun ModeChip(label: String, active: Boolean, onClick: () -> Unit) {
    val p = LocalLuminaPalette.current
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(6.dp))
            .background(if (active) p.primaryContainer else p.surfaceHigh)
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 6.dp),
    ) {
        Text(
            text = label,
            fontFamily = PlusJakartaSans,
            fontWeight = FontWeight.SemiBold,
            fontSize = 12.sp,
            color = if (active) p.onPrimaryContainer else p.onSurfaceVariant,
        )
    }
}

private fun hitTestWord(
    segments: List<SegmentDto>,
    pdfX: Float,
    pdfY: Float,
    snapPt: Float,
): Triple<SegmentDto, String, RectFDto>? {
    var best: Triple<SegmentDto, String, RectFDto>? = null
    var bestDist = snapPt
    for (seg in segments) {
        for (sp in seg.spans) {
            val d = sp.rect.distTo(pdfX, pdfY)
            if (d <= bestDist) {
                val word = extractSpanText(seg.textEn, sp.start, sp.end)
                if (word.isNotBlank()) {
                    bestDist = d
                    best = Triple(seg, word, sp.rect)
                }
            }
        }
    }
    return best
}

private fun extractSpanText(utf8Text: String, byteStart: Int, byteEnd: Int): String {
    val bytes = utf8Text.toByteArray(Charsets.UTF_8)
    val s = byteStart.coerceIn(0, bytes.size)
    val e = byteEnd.coerceIn(s, bytes.size)
    return String(bytes, s, e - s, Charsets.UTF_8)
}

private fun buildPageNarrationText(reader: ReaderUiState): String {
    val segs = reader.editorial?.paragraphs?.flatMap { it.segments }
        ?: reader.pdfMeta?.segments
        ?: return ""
    return segs.filter { it.kind == "text" }.joinToString(" ") { it.textEn }.take(2500)
}

package br.leitor.ui.screens

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import br.leitor.audio.PronunciationSpeaker
import br.leitor.engine.VocabDto
import br.leitor.engine.VocabListDto
import br.leitor.ui.components.LuminaIcons
import br.leitor.ui.theme.Literata
import br.leitor.ui.theme.LocalLuminaPalette
import br.leitor.ui.theme.PlusJakartaSans

/**
 * Tela de Vocabulário Minimalista — fiel ao protótipo Stitch (Vocabulário Minimalista - Tablet).
 * Sem dashboards, gráficos ou contadores de sequência.
 */
@Composable
fun VocabularyScreen(
    vocab: VocabListDto,
    mode: String,
    query: String,
    speaker: PronunciationSpeaker,
    onModeChange: (String) -> Unit,
    onQueryChange: (String) -> Unit,
    onReview: (Long, Int) -> Unit,
    onDelete: (Long) -> Unit,
    modifier: Modifier = Modifier,
) {
    val p = LocalLuminaPalette.current
    val speaking by speaker.speaking.collectAsState()

    Column(
        modifier = modifier
            .fillMaxSize()
            .padding(horizontal = 24.dp, vertical = 20.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        // Alternador discreto: Revisão | Salvas
        Row(
            modifier = Modifier
                .widthIn(max = 680.dp)
                .fillMaxWidth()
                .padding(bottom = 24.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(
                modifier = Modifier
                    .clip(RoundedCornerShape(10.dp))
                    .background(p.surfaceLow)
                    .padding(4.dp),
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                SegmentTab(
                    label = "Revisar (${vocab.dueCount})",
                    active = mode == "due",
                    onClick = { onModeChange("due") },
                )
                SegmentTab(
                    label = "Salvas (${vocab.totalCount})",
                    active = mode == "all",
                    onClick = { onModeChange("all") },
                )
            }

            if (mode == "all") {
                Row(
                    modifier = Modifier
                        .widthIn(min = 160.dp, max = 260.dp)
                        .height(36.dp)
                        .clip(RoundedCornerShape(8.dp))
                        .background(p.surfaceLow)
                        .padding(horizontal = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Icon(LuminaIcons.Search, null, tint = p.outline, modifier = Modifier.size(16.dp))
                    Box(Modifier.weight(1f)) {
                        if (query.isEmpty()) {
                            Text("Filtrar…", fontFamily = PlusJakartaSans, fontSize = 13.sp, color = p.outline)
                        }
                        BasicTextField(
                            value = query,
                            onValueChange = onQueryChange,
                            singleLine = true,
                            cursorBrush = SolidColor(p.primary),
                            textStyle = TextStyle(fontFamily = PlusJakartaSans, fontSize = 13.sp, color = p.onSurface),
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                }
            }
        }

        if (mode == "due") {
            Box(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth(),
                contentAlignment = Alignment.Center,
            ) {
                val current = vocab.items.firstOrNull()
                if (current == null) {
                    EmptyReviewCard(
                        totalSaved = vocab.totalCount,
                        onSeeAll = { onModeChange("all") },
                    )
                } else {
                    AnimatedContent(
                        targetState = current,
                        transitionSpec = {
                            (fadeIn(tween(280)) + slideInVertically(tween(300)) { 18 }) togetherWith fadeOut(tween(150))
                        },
                        label = "flashcard",
                    ) { card ->
                        MinimalFlashcard(
                            card = card,
                            speaking = speaking,
                            onSpeak = { speaker.speak(card.term) },
                            onReview = { rating -> onReview(card.id, rating) },
                        )
                    }
                }
            }
        } else {
            if (vocab.items.isEmpty()) {
                Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                    Text(
                        text = "Nenhuma palavra salva ainda. Toque em qualquer palavra durante a leitura.",
                        fontFamily = Literata,
                        fontSize = 16.sp,
                        color = p.onSurfaceVariant,
                    )
                }
            } else {
                LazyColumn(
                    modifier = Modifier.widthIn(max = 680.dp).fillMaxWidth().weight(1f),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    items(vocab.items, key = { it.id }) { item ->
                        SavedVocabRow(
                            item = item,
                            onSpeak = { speaker.speak(item.term) },
                            onDelete = { onDelete(item.id) },
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun MinimalFlashcard(
    card: VocabDto,
    speaking: Boolean,
    onSpeak: () -> Unit,
    onReview: (Int) -> Unit,
) {
    val p = LocalLuminaPalette.current
    var revealed by remember(card.id) { mutableStateOf(false) }

    Column(
        modifier = Modifier
            .widthIn(max = 660.dp)
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .background(p.surfaceLow)
            .clickable { if (!revealed) revealed = true }
            .padding(32.dp),
        verticalArrangement = Arrangement.spacedBy(24.dp),
    ) {
        // 1. Headword & Audio
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(
                    text = card.term,
                    fontFamily = PlusJakartaSans,
                    fontWeight = FontWeight.SemiBold,
                    fontSize = 36.sp,
                    letterSpacing = (-0.6).sp,
                    color = p.onSurface,
                )
                if (card.pos.isNotBlank()) {
                    Text(
                        text = card.pos,
                        fontFamily = Literata,
                        fontStyle = FontStyle.Italic,
                        fontSize = 15.sp,
                        color = p.onSurfaceVariant,
                    )
                }
            }
            Box(
                modifier = Modifier
                    .size(44.dp)
                    .clip(CircleShape)
                    .background(p.surfaceContainer)
                    .clickable(onClick = onSpeak),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = if (speaking) LuminaIcons.GraphicEq else LuminaIcons.VolumeUp,
                    contentDescription = "Ouvir pronúncia",
                    tint = p.primary,
                    modifier = Modifier.size(22.dp),
                )
            }
        }

        // 2. Citação Literária com palavra destacada
        if (card.contextEn.isNotBlank()) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .border(0.dp, Color.Transparent),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Box(Modifier.fillMaxWidth().height(1.dp).background(p.outlineVariant.copy(alpha = 0.4f)))
                Spacer(Modifier.height(4.dp))
                Text(
                    text = highlightWordInQuote(card.contextEn, card.surface.ifBlank { card.term }, p.primary, p.primaryFixed),
                    fontFamily = Literata,
                    fontStyle = FontStyle.Italic,
                    fontSize = 19.sp,
                    lineHeight = 30.sp,
                    color = p.onSurface,
                )
                if (card.bookTitle.isNotBlank()) {
                    Text(
                        text = "— ${card.bookTitle}",
                        fontFamily = PlusJakartaSans,
                        fontSize = 13.sp,
                        color = p.onSurfaceVariant,
                    )
                }
                Spacer(Modifier.height(4.dp))
                Box(Modifier.fillMaxWidth().height(1.dp).background(p.outlineVariant.copy(alpha = 0.4f)))
            }
        }

        // 3. Significado em Português & Explicação
        if (!revealed) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(10.dp))
                    .background(p.surfaceContainer)
                    .clickable { revealed = true }
                    .padding(vertical = 14.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = "Mostrar significado",
                    fontFamily = PlusJakartaSans,
                    fontWeight = FontWeight.Medium,
                    fontSize = 14.sp,
                    color = p.onSurfaceVariant,
                )
            }
        } else {
            AnimatedVisibility(visible = true, enter = fadeIn()) {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (card.translations.isNotBlank()) {
                        Text(
                            text = card.translations,
                            fontFamily = PlusJakartaSans,
                            fontWeight = FontWeight.Medium,
                            fontSize = 22.sp,
                            color = p.primary,
                        )
                    }
                    val detail = card.definition.ifBlank { card.contextPt }
                    if (detail.isNotBlank()) {
                        Text(
                            text = detail,
                            fontFamily = PlusJakartaSans,
                            fontSize = 15.sp,
                            lineHeight = 22.sp,
                            color = p.onSurfaceVariant,
                        )
                    }
                }
            }

            // 4. Barra de Avaliação FSRS de 4 botões (Repetir · Difícil · Bom · Fácil)
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                val labels = listOf("Repetir", "Difícil", "Bom", "Fácil")
                labels.forEachIndexed { idx, lbl ->
                    val isGood = idx == 2
                    val interval = card.intervals.getOrNull(idx).orEmpty()
                    Column(
                        modifier = Modifier
                            .weight(1f)
                            .clip(RoundedCornerShape(8.dp))
                            .background(if (isGood) p.primaryContainer else p.surfaceContainer)
                            .clickable { onReview(idx + 1) }
                            .padding(vertical = 11.dp, horizontal = 6.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        Text(
                            text = lbl,
                            fontFamily = PlusJakartaSans,
                            fontWeight = FontWeight.SemiBold,
                            fontSize = 13.sp,
                            color = if (isGood) p.onPrimaryContainer else p.onSurface,
                        )
                        if (interval.isNotBlank()) {
                            Text(
                                text = interval,
                                fontFamily = PlusJakartaSans,
                                fontSize = 10.sp,
                                color = if (isGood) p.onPrimaryContainer.copy(alpha = 0.8f) else p.outline,
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun SavedVocabRow(
    item: VocabDto,
    onSpeak: () -> Unit,
    onDelete: () -> Unit,
) {
    val p = LocalLuminaPalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(p.surfaceLow)
            .padding(horizontal = 16.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    text = item.term,
                    fontFamily = PlusJakartaSans,
                    fontWeight = FontWeight.SemiBold,
                    fontSize = 16.sp,
                    color = p.onSurface,
                )
                if (item.pos.isNotBlank()) {
                    Text(
                        text = item.pos,
                        fontFamily = Literata,
                        fontStyle = FontStyle.Italic,
                        fontSize = 13.sp,
                        color = p.outline,
                    )
                }
            }
            if (item.translations.isNotBlank()) {
                Text(
                    text = item.translations,
                    fontFamily = PlusJakartaSans,
                    fontSize = 14.sp,
                    color = p.primary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (item.bookTitle.isNotBlank()) {
                Text(
                    text = "${item.bookTitle} · ${item.dueLabel}",
                    fontFamily = PlusJakartaSans,
                    fontSize = 11.sp,
                    color = p.outline,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Box(
                modifier = Modifier
                    .size(34.dp)
                    .clip(CircleShape)
                    .background(p.surfaceContainer)
                    .clickable(onClick = onSpeak),
                contentAlignment = Alignment.Center,
            ) {
                Icon(LuminaIcons.VolumeUp, "Ouvir", tint = p.primary, modifier = Modifier.size(16.dp))
            }
            Box(
                modifier = Modifier
                    .size(34.dp)
                    .clip(CircleShape)
                    .background(p.surfaceContainer)
                    .clickable(onClick = onDelete),
                contentAlignment = Alignment.Center,
            ) {
                Icon(LuminaIcons.Delete, "Excluir", tint = p.onSurfaceVariant, modifier = Modifier.size(16.dp))
            }
        }
    }
}

@Composable
private fun EmptyReviewCard(totalSaved: Int, onSeeAll: () -> Unit) {
    val p = LocalLuminaPalette.current
    Column(
        modifier = Modifier
            .widthIn(max = 520.dp)
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .background(p.surfaceLow)
            .padding(36.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(
            text = if (totalSaved == 0) "Seu vocabulário está vazio" else "Tudo revisado por agora",
            fontFamily = PlusJakartaSans,
            fontWeight = FontWeight.SemiBold,
            fontSize = 20.sp,
            color = p.onSurface,
        )
        Text(
            text = if (totalSaved == 0) {
                "Toque em qualquer palavra durante a leitura para salvar um cartão com a frase do livro."
            } else {
                "Volte mais tarde quando o algoritmo FSRS agendar a próxima revisão."
            },
            fontFamily = Literata,
            fontSize = 15.sp,
            color = p.onSurfaceVariant,
        )
        if (totalSaved > 0) {
            Box(
                modifier = Modifier
                    .clip(RoundedCornerShape(8.dp))
                    .background(p.surfaceContainer)
                    .clickable(onClick = onSeeAll)
                    .padding(horizontal = 16.dp, vertical = 10.dp),
            ) {
                Text(
                    text = "Ver palavras salvas ($totalSaved)",
                    fontFamily = PlusJakartaSans,
                    fontWeight = FontWeight.Medium,
                    fontSize = 13.sp,
                    color = p.primary,
                )
            }
        }
    }
}

@Composable
private fun SegmentTab(label: String, active: Boolean, onClick: () -> Unit) {
    val p = LocalLuminaPalette.current
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(7.dp))
            .background(if (active) p.surfaceHigh else Color.Transparent)
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 8.dp),
    ) {
        Text(
            text = label,
            fontFamily = PlusJakartaSans,
            fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal,
            fontSize = 13.sp,
            color = if (active) p.onSurface else p.onSurfaceVariant,
        )
    }
}

private fun highlightWordInQuote(quote: String, target: String, primary: Color, fixed: Color) = buildAnnotatedString {
    val cleanQuote = "“${quote.trim()}”"
    append(cleanQuote)
    if (target.isNotBlank()) {
        val idx = cleanQuote.lowercase().indexOf(target.lowercase())
        if (idx >= 0) {
            addStyle(
                SpanStyle(
                    background = primary.copy(alpha = 0.16f),
                    color = fixed,
                    fontStyle = FontStyle.Normal,
                    fontWeight = FontWeight.Medium,
                ),
                idx,
                (idx + target.length).coerceAtMost(cleanQuote.length),
            )
        }
    }
}

package br.leitor.ui.screens

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.slideInVertically
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import br.leitor.engine.BookDto
import br.leitor.ui.AppTab
import br.leitor.ui.AppUiState
import br.leitor.ui.components.LuminaIcons
import br.leitor.ui.theme.Literata
import br.leitor.ui.theme.LocalLuminaPalette
import br.leitor.ui.theme.PlusJakartaSans
import java.util.Calendar

@Composable
fun LuminaShell(
    state: AppUiState,
    onSelectTab: (AppTab) -> Unit,
    onAddBook: () -> Unit,
    onToggleTheme: () -> Unit,
    onSearchChange: (String) -> Unit,
    content: @Composable (Modifier) -> Unit,
) {
    val palette = LocalLuminaPalette.current
    BoxWithConstraints(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.surface),
    ) {
        val isWide = maxWidth >= 720.dp
        if (isWide) {
            Row(modifier = Modifier.fillMaxSize()) {
                LuminaSidebar(
                    activeTab = state.tab,
                    vocabDue = state.vocab.dueCount,
                    onSelectTab = onSelectTab,
                    onAddBook = onAddBook,
                )
                Column(modifier = Modifier.weight(1f).fillMaxHeight()) {
                    LuminaTopBar(
                        searchQuery = state.searchQuery,
                        showSearch = state.tab == AppTab.LIBRARY,
                        onSearchChange = onSearchChange,
                        onToggleTheme = onToggleTheme,
                        onAddBook = onAddBook,
                    )
                    content(Modifier.weight(1f).fillMaxWidth())
                }
            }
        } else {
            Column(modifier = Modifier.fillMaxSize()) {
                LuminaTopBar(
                    searchQuery = state.searchQuery,
                    showSearch = state.tab == AppTab.LIBRARY,
                    onSearchChange = onSearchChange,
                    onToggleTheme = onToggleTheme,
                    onAddBook = onAddBook,
                )
                content(Modifier.weight(1f).fillMaxWidth())
                LuminaBottomNav(
                    activeTab = state.tab,
                    onSelectTab = onSelectTab,
                )
            }
        }
    }
}

@Composable
private fun LuminaSidebar(
    activeTab: AppTab,
    vocabDue: Int,
    onSelectTab: (AppTab) -> Unit,
    onAddBook: () -> Unit,
) {
    val p = LocalLuminaPalette.current
    Column(
        modifier = Modifier
            .width(232.dp)
            .fillMaxHeight()
            .background(p.surfaceLowest)
            .padding(16.dp),
        verticalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(24.dp)) {
            Row(
                modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Box(
                    modifier = Modifier
                        .size(30.dp)
                        .clip(RoundedCornerShape(8.dp))
                        .background(p.surfaceHigh),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = LuminaIcons.Book,
                        contentDescription = null,
                        tint = p.primary,
                        modifier = Modifier.size(18.dp),
                    )
                }
                Column {
                    Text(
                        text = "Lumina",
                        fontFamily = PlusJakartaSans,
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 18.sp,
                        color = p.onSurface,
                        lineHeight = 20.sp,
                    )
                    Text(
                        text = "IMMERSION",
                        fontFamily = PlusJakartaSans,
                        fontWeight = FontWeight.Medium,
                        fontSize = 10.sp,
                        letterSpacing = 1.6.sp,
                        color = p.onSurfaceVariant,
                    )
                }
            }

            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                SidebarNavItem(
                    label = "Biblioteca",
                    icon = LuminaIcons.Library,
                    active = activeTab == AppTab.LIBRARY,
                    onClick = { onSelectTab(AppTab.LIBRARY) },
                )
                SidebarNavItem(
                    label = "Leitor",
                    icon = LuminaIcons.Book,
                    active = activeTab == AppTab.READER,
                    onClick = { onSelectTab(AppTab.READER) },
                )
                SidebarNavItem(
                    label = if (vocabDue > 0) "Vocabulário ($vocabDue)" else "Vocabulário",
                    icon = LuminaIcons.Cards,
                    active = activeTab == AppTab.VOCABULARY,
                    onClick = { onSelectTab(AppTab.VOCABULARY) },
                )
                SidebarNavItem(
                    label = "Ajustes",
                    icon = LuminaIcons.Settings,
                    active = activeTab == AppTab.SETTINGS,
                    onClick = { onSelectTab(AppTab.SETTINGS) },
                )
            }
        }

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(10.dp))
                .background(p.surfaceLow)
                .clickable(onClick = onAddBook)
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Icon(
                imageVector = LuminaIcons.Add,
                contentDescription = "Adicionar livro",
                tint = p.primary,
                modifier = Modifier.size(18.dp),
            )
            Text(
                text = "Adicionar PDF",
                fontFamily = PlusJakartaSans,
                fontWeight = FontWeight.Medium,
                fontSize = 14.sp,
                color = p.onSurface,
            )
        }
    }
}

@Composable
private fun SidebarNavItem(
    label: String,
    icon: ImageVector,
    active: Boolean,
    onClick: () -> Unit,
) {
    val p = LocalLuminaPalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(8.dp))
            .background(if (active) p.surfaceHigh else p.surfaceLowest)
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 11.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Icon(
            imageVector = icon,
            contentDescription = label,
            tint = if (active) p.onSurface else p.onSurfaceVariant,
            modifier = Modifier.size(20.dp),
        )
        Text(
            text = label,
            fontFamily = PlusJakartaSans,
            fontWeight = if (active) FontWeight.Medium else FontWeight.Normal,
            fontSize = 15.sp,
            color = if (active) p.onSurface else p.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun LuminaBottomNav(
    activeTab: AppTab,
    onSelectTab: (AppTab) -> Unit,
) {
    val p = LocalLuminaPalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .background(p.surfaceLowest)
            .padding(horizontal = 12.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.SpaceEvenly,
    ) {
        listOf(
            Triple(AppTab.LIBRARY, "Biblioteca", LuminaIcons.Library),
            Triple(AppTab.READER, "Leitor", LuminaIcons.Book),
            Triple(AppTab.VOCABULARY, "Vocabulário", LuminaIcons.Cards),
            Triple(AppTab.SETTINGS, "Ajustes", LuminaIcons.Settings),
        ).forEach { (tab, label, icon) ->
            val active = activeTab == tab
            Column(
                modifier = Modifier
                    .clip(RoundedCornerShape(8.dp))
                    .background(if (active) p.surfaceHigh else p.surfaceLowest)
                    .clickable { onSelectTab(tab) }
                    .padding(horizontal = 14.dp, vertical = 8.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Icon(
                    imageVector = icon,
                    contentDescription = label,
                    tint = if (active) p.primary else p.onSurfaceVariant,
                    modifier = Modifier.size(20.dp),
                )
                Text(
                    text = label,
                    fontFamily = PlusJakartaSans,
                    fontSize = 11.sp,
                    fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal,
                    color = if (active) p.onSurface else p.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun LuminaTopBar(
    searchQuery: String,
    showSearch: Boolean,
    onSearchChange: (String) -> Unit,
    onToggleTheme: () -> Unit,
    onAddBook: () -> Unit,
) {
    val p = LocalLuminaPalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .height(64.dp)
            .background(p.surface)
            .padding(horizontal = 24.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        if (showSearch) {
            Row(
                modifier = Modifier
                    .weight(1f)
                    .widthIn(max = 420.dp)
                    .height(38.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .background(p.surfaceLow)
                    .padding(horizontal = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(
                    imageVector = LuminaIcons.Search,
                    contentDescription = null,
                    tint = p.outline,
                    modifier = Modifier.size(18.dp),
                )
                Box(modifier = Modifier.weight(1f)) {
                    if (searchQuery.isEmpty()) {
                        Text(
                            text = "Buscar na estante...",
                            fontFamily = PlusJakartaSans,
                            fontSize = 13.sp,
                            color = p.outline,
                        )
                    }
                    BasicTextField(
                        value = searchQuery,
                        onValueChange = onSearchChange,
                        singleLine = true,
                        cursorBrush = SolidColor(p.primary),
                        textStyle = TextStyle(
                            fontFamily = PlusJakartaSans,
                            fontSize = 13.sp,
                            color = p.onSurface,
                        ),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                if (searchQuery.isNotEmpty()) {
                    Icon(
                        imageVector = LuminaIcons.Close,
                        contentDescription = "Limpar",
                        tint = p.outline,
                        modifier = Modifier
                            .size(16.dp)
                            .clickable { onSearchChange("") },
                    )
                }
            }
        } else {
            Spacer(Modifier.weight(1f))
        }

        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(38.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .clickable(onClick = onToggleTheme),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = if (p.isDark) LuminaIcons.Moon else LuminaIcons.Sun,
                    contentDescription = "Alternar tema",
                    tint = p.onSurfaceVariant,
                    modifier = Modifier.size(20.dp),
                )
            }
            Box(
                modifier = Modifier
                    .size(38.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .background(p.surfaceLow)
                    .clickable(onClick = onAddBook),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = LuminaIcons.Add,
                    contentDescription = "Adicionar PDF",
                    tint = p.primary,
                    modifier = Modifier.size(20.dp),
                )
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun LibraryScreen(
    state: AppUiState,
    onOpenBook: (Long) -> Unit,
    onAddBook: () -> Unit,
    onRefreshCover: (BookDto) -> Unit,
    onEditBookMeta: (Long, String, String) -> Unit,
    onDeleteBook: (Long) -> Unit,
    modifier: Modifier = Modifier,
) {
    val p = LocalLuminaPalette.current
    var visible by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { visible = true }

    var editingBook by remember { mutableStateOf<BookDto?>(null) }

    val query = state.searchQuery.trim().lowercase()
    val filtered = remember(state.books, query) {
        if (query.isEmpty()) state.books
        else state.books.filter {
            it.title.lowercase().contains(query) || it.author.lowercase().contains(query)
        }
    }
    val featured = filtered.firstOrNull()
    val shelf = filtered

    BoxWithConstraints(modifier = modifier.fillMaxSize()) {
        val isWide = maxWidth >= 660.dp
        val columns = if (isWide) 3 else 2
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = if (isWide) 36.dp else 20.dp, vertical = 20.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Column(
                modifier = Modifier.widthIn(max = 940.dp).fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(32.dp),
            ) {
                // 1. Saudação simples e elegante no topo (sem dashboards).
                Text(
                    text = greetingByHour(),
                    fontFamily = PlusJakartaSans,
                    fontWeight = FontWeight.SemiBold,
                    fontSize = if (isWide) 36.sp else 28.sp,
                    letterSpacing = (-0.5).sp,
                    color = p.onSurface,
                )

                if (state.books.isEmpty()) {
                    EmptyLibraryCard(onAddBook = onAddBook)
                } else {
                    // 2. Seção principal "CONTINUAR LENDO"
                    if (featured != null && query.isEmpty()) {
                        AnimatedVisibility(
                            visible = visible,
                            enter = fadeIn() + slideInVertically { it / 6 },
                        ) {
                            Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
                                Text(
                                    text = "CONTINUAR LENDO",
                                    fontFamily = PlusJakartaSans,
                                    fontWeight = FontWeight.SemiBold,
                                    fontSize = 12.sp,
                                    letterSpacing = 1.6.sp,
                                    color = p.onSurfaceVariant,
                                )
                                ContinueReadingCard(
                                    book = featured,
                                    cover = state.covers[featured.id],
                                    onOpen = { onOpenBook(featured.id) },
                                    onRefreshCover = { onRefreshCover(featured) },
                                    onEditMeta = { editingBook = featured },
                                    onDelete = { onDeleteBook(featured.id) },
                                )
                            }
                        }
                    }

                    // 3. Estante limpa e arejada ("SUA ESTANTE")
                    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
                        Text(
                            text = if (query.isEmpty()) "SUA ESTANTE" else "RESULTADOS",
                            fontFamily = PlusJakartaSans,
                            fontWeight = FontWeight.SemiBold,
                            fontSize = 12.sp,
                            letterSpacing = 1.6.sp,
                            color = p.onSurfaceVariant,
                        )
                        val rows = shelf.chunked(columns)
                        if (shelf.isEmpty()) {
                            Text(
                                text = "Nenhum livro encontrado para \"${state.searchQuery.trim()}\".",
                                fontFamily = PlusJakartaSans,
                                fontSize = 14.sp,
                                color = p.onSurfaceVariant,
                            )
                        }
                        Column(verticalArrangement = Arrangement.spacedBy(20.dp)) {
                            rows.forEach { rowItems ->
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.spacedBy(20.dp),
                                ) {
                                    rowItems.forEach { book ->
                                        ShelfBookCard(
                                            book = book,
                                            cover = state.covers[book.id],
                                            onOpen = { onOpenBook(book.id) },
                                            onRefreshCover = { onRefreshCover(book) },
                                            onEditMeta = { editingBook = book },
                                            onDelete = { onDeleteBook(book.id) },
                                            modifier = Modifier.weight(1f),
                                        )
                                    }
                                    repeat(columns - rowItems.size) {
                                        Spacer(Modifier.weight(1f))
                                    }
                                }
                            }
                        }
                    }
                }

                Spacer(Modifier.height(24.dp))
            }
        }
    }

    editingBook?.let { b ->
        EditBookMetaDialog(
            book = b,
            onDismiss = { editingBook = null },
            onSave = { title, author ->
                onEditBookMeta(b.id, title, author)
                editingBook = null
            },
        )
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ContinueReadingCard(
    book: BookDto,
    cover: androidx.compose.ui.graphics.ImageBitmap?,
    onOpen: () -> Unit,
    onRefreshCover: () -> Unit,
    onEditMeta: () -> Unit,
    onDelete: () -> Unit,
) {
    val p = LocalLuminaPalette.current
    var menuOpen by remember { mutableStateOf(false) }

    Box {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(12.dp))
                .background(p.surfaceContainer)
                .combinedClickable(onClick = onOpen, onLongClick = { menuOpen = true }),
        ) {
            Box(
                modifier = Modifier
                    .width(188.dp)
                    .aspectRatio(2f / 3f)
                    .background(p.surfaceHighest),
                contentAlignment = Alignment.Center,
            ) {
                if (cover != null) {
                    Image(
                        bitmap = cover,
                        contentDescription = book.title,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.fillMaxSize(),
                    )
                }
            }

            Column(
                modifier = Modifier
                    .weight(1f)
                    .padding(28.dp),
                verticalArrangement = Arrangement.SpaceBetween,
            ) {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    val subtitleMeta = buildString {
                        append("PÁGINA ${book.lastPage + 1} DE ${book.pageCount.coerceAtLeast(1)}")
                        if (book.status != "ready" && book.translatePct in 1..99) {
                            append(" · TRADUÇÃO ${book.translatePct}%")
                        }
                    }
                    Text(
                        text = subtitleMeta,
                        fontFamily = PlusJakartaSans,
                        fontWeight = FontWeight.Medium,
                        fontSize = 11.sp,
                        letterSpacing = 1.4.sp,
                        color = p.primary,
                    )
                    Text(
                        text = book.title,
                        fontFamily = PlusJakartaSans,
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 26.sp,
                        lineHeight = 34.sp,
                        color = p.onSurface,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (book.author.isNotBlank()) {
                        Text(
                            text = book.author,
                            fontFamily = Literata,
                            fontStyle = FontStyle.Italic,
                            fontSize = 17.sp,
                            color = p.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }

                Spacer(Modifier.height(24.dp))

                Row(
                    modifier = Modifier
                        .clip(RoundedCornerShape(8.dp))
                        .background(p.primaryContainer)
                        .clickable(onClick = onOpen)
                        .padding(horizontal = 20.dp, vertical = 11.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(
                        imageVector = LuminaIcons.Book,
                        contentDescription = null,
                        tint = p.onPrimaryContainer,
                        modifier = Modifier.size(18.dp),
                    )
                    Text(
                        text = "Continuar Leitura",
                        fontFamily = PlusJakartaSans,
                        fontWeight = FontWeight.Medium,
                        fontSize = 14.sp,
                        color = p.onPrimaryContainer,
                    )
                }
            }
        }

        BookContextMenu(
            expanded = menuOpen,
            onDismiss = { menuOpen = false },
            onRefreshCover = { menuOpen = false; onRefreshCover() },
            onEditMeta = { menuOpen = false; onEditMeta() },
            onDelete = { menuOpen = false; onDelete() },
        )
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ShelfBookCard(
    book: BookDto,
    cover: androidx.compose.ui.graphics.ImageBitmap?,
    onOpen: () -> Unit,
    onRefreshCover: () -> Unit,
    onEditMeta: () -> Unit,
    onDelete: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val p = LocalLuminaPalette.current
    var menuOpen by remember { mutableStateOf(false) }

    Box(modifier = modifier) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(12.dp))
                .background(p.surfaceContainer)
                .combinedClickable(onClick = onOpen, onLongClick = { menuOpen = true })
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .aspectRatio(2f / 3f)
                    .clip(RoundedCornerShape(8.dp))
                    .background(p.surfaceHighest),
                contentAlignment = Alignment.Center,
            ) {
                if (cover != null) {
                    Image(
                        bitmap = cover,
                        contentDescription = book.title,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.fillMaxSize(),
                    )
                }
            }
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(
                    text = book.title,
                    fontFamily = PlusJakartaSans,
                    fontWeight = FontWeight.SemiBold,
                    fontSize = 16.sp,
                    color = p.onSurface,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = book.author.ifBlank { "${book.pageCount} páginas" },
                    fontFamily = Literata,
                    fontStyle = FontStyle.Italic,
                    fontSize = 14.sp,
                    color = p.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }

        BookContextMenu(
            expanded = menuOpen,
            onDismiss = { menuOpen = false },
            onRefreshCover = { menuOpen = false; onRefreshCover() },
            onEditMeta = { menuOpen = false; onEditMeta() },
            onDelete = { menuOpen = false; onDelete() },
        )
    }
}

@Composable
private fun BookContextMenu(
    expanded: Boolean,
    onDismiss: () -> Unit,
    onRefreshCover: () -> Unit,
    onEditMeta: () -> Unit,
    onDelete: () -> Unit,
) {
    DropdownMenu(expanded = expanded, onDismissRequest = onDismiss) {
        DropdownMenuItem(text = { Text("Buscar / recriar capa") }, onClick = onRefreshCover)
        DropdownMenuItem(text = { Text("Editar título e autor") }, onClick = onEditMeta)
        DropdownMenuItem(text = { Text("Remover da estante") }, onClick = onDelete)
    }
}

@Composable
private fun EmptyLibraryCard(onAddBook: () -> Unit) {
    val p = LocalLuminaPalette.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .background(p.surfaceLow)
            .padding(40.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Icon(
            imageVector = LuminaIcons.Book,
            contentDescription = null,
            tint = p.primary,
            modifier = Modifier.size(36.dp),
        )
        Text(
            text = "Sua estante está vazia",
            fontFamily = PlusJakartaSans,
            fontWeight = FontWeight.SemiBold,
            fontSize = 20.sp,
            color = p.onSurface,
        )
        Text(
            text = "Adicione um livro em PDF para ler em inglês com tradução instantânea offline.",
            fontFamily = Literata,
            fontSize = 15.sp,
            color = p.onSurfaceVariant,
        )
        Row(
            modifier = Modifier
                .clip(RoundedCornerShape(8.dp))
                .background(p.primaryContainer)
                .clickable(onClick = onAddBook)
                .padding(horizontal = 20.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Icon(
                imageVector = LuminaIcons.Add,
                contentDescription = null,
                tint = p.onPrimaryContainer,
                modifier = Modifier.size(18.dp),
            )
            Text(
                text = "Adicionar livro em PDF",
                fontFamily = PlusJakartaSans,
                fontWeight = FontWeight.Medium,
                fontSize = 14.sp,
                color = p.onPrimaryContainer,
            )
        }
    }
}

@Composable
private fun EditBookMetaDialog(
    book: BookDto,
    onDismiss: () -> Unit,
    onSave: (String, String) -> Unit,
) {
    var title by remember(book.id) { mutableStateOf(book.title) }
    var author by remember(book.id) { mutableStateOf(book.author) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Editar livro") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                OutlinedTextField(value = title, onValueChange = { title = it }, label = { Text("Título") }, singleLine = true)
                OutlinedTextField(value = author, onValueChange = { author = it }, label = { Text("Autor") }, singleLine = true)
            }
        },
        confirmButton = {
            TextButton(onClick = { onSave(title, author) }) { Text("Salvar") }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("Cancelar") }
        },
    )
}

private fun greetingByHour(): String {
    val h = Calendar.getInstance().get(Calendar.HOUR_OF_DAY)
    return when {
        h < 12 -> "Bom dia"
        h < 18 -> "Boa tarde"
        else -> "Boa noite"
    }
}

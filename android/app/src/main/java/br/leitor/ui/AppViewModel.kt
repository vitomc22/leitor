package br.leitor.ui

import android.app.Application
import android.content.Context
import android.graphics.Bitmap
import android.util.Log
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import br.leitor.audio.PronunciationSpeaker
import br.leitor.cover.CoverRepository
import br.leitor.engine.AssetExtractor
import br.leitor.engine.BookDto
import br.leitor.engine.EditorialPageDto
import br.leitor.engine.EngineBridge
import br.leitor.engine.NativeEngine
import br.leitor.engine.PdfPageMeta
import br.leitor.engine.VocabListDto
import br.leitor.engine.WordCardDto
import br.leitor.ui.theme.ReaderThemeMode
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import kotlin.math.roundToInt

enum class AppTab { LIBRARY, READER, VOCABULARY, SETTINGS }

data class ReaderPrefs(
    val theme: ReaderThemeMode = ReaderThemeMode.LUMINA,
    val fontSizeSp: Int = 19,
    val twoColumnsLandscape: Boolean = true,
    val contrast: Int = 0, // 0 normal, 1 forte, 2 máx
    val thicken: Boolean = false,
    val whiten: Boolean = false,
    val autoCrop: Boolean = true,
    val batteryGuard: Boolean = true,
)

data class ReaderUiState(
    val book: BookDto? = null,
    val page: Int = 0,
    val viewMode: String = "pdf", // "pdf" | "editorial_en" | "editorial_pt"
    val pdfBitmap: ImageBitmap? = null,
    val pdfMeta: PdfPageMeta? = null,
    val editorial: EditorialPageDto? = null,
    val loading: Boolean = false,
    val activeWord: WordCardDto? = null,
    val activeWordSpan: br.leitor.engine.RectFDto? = null,
    val activeSegmentId: Long? = null,
    val pageTurnDirection: Int = 0, // -1 prev, +1 next
)

data class AppUiState(
    val tab: AppTab = AppTab.LIBRARY,
    val assetsReady: Boolean = false,
    val books: List<BookDto> = emptyList(),
    val covers: Map<Long, ImageBitmap> = emptyMap(),
    val searchQuery: String = "",
    val prefs: ReaderPrefs = ReaderPrefs(),
    val reader: ReaderUiState = ReaderUiState(),
    val vocabMode: String = "due", // "due" | "all"
    val vocabQuery: String = "",
    val vocab: VocabListDto = VocabListDto(),
    val toast: String? = null,
)

class AppViewModel(application: Application) : AndroidViewModel(application) {
    private val prefsStore = application.getSharedPreferences("lumina_prefs", Context.MODE_PRIVATE)
    val coverRepo = CoverRepository(application)
    val speaker = PronunciationSpeaker(application)

    private val _ui = MutableStateFlow(AppUiState(prefs = loadPrefs()))
    val ui: StateFlow<AppUiState> = _ui.asStateFlow()

    private var lastRenderWidthPx: Int = 1080
    private var openFdCallback: ((String) -> Int)? = null
    private var serviceCallback: ((String, Int, Int) -> Unit)? = null
    private var initialized = false

    fun attachHost(
        openFd: (String) -> Int,
        onService: (String, Int, Int) -> Unit,
    ) {
        openFdCallback = openFd
        serviceCallback = onService
        if (initialized) return
        initialized = true

        val ctx = getApplication<Application>()
        val bridge = object : EngineBridge {
            override fun openFd(uri: String): Int = openFdCallback?.invoke(uri) ?: -1
            override fun onNativeEvent(json: String) = handleNativeEvent(json)
            override fun onServiceState(title: String, pct: Int, state: Int) {
                serviceCallback?.invoke(title, pct, state)
            }
        }
        val filesDir = ctx.filesDir.absolutePath
        val extDir = ctx.getExternalFilesDir(null)?.absolutePath.orEmpty()
        val initRes = NativeEngine.nativeInit(bridge, filesDir, extDir)
        if (initRes != "ok") {
            Log.e("leitor", "Falha ao iniciar motor nativo: $initRes")
            showToast("Erro ao iniciar motor: $initRes")
            return
        }
        NativeEngine.nativeSetBatteryGuard(_ui.value.prefs.batteryGuard)

        viewModelScope.launch(Dispatchers.IO) {
            runCatching { AssetExtractor.extractAll(ctx) }
                .onSuccess { NativeEngine.nativeSetAssetsReady(true) }
                .onFailure { Log.e("leitor", "AssetExtractor: $it") }
        }
        refreshBooks()
        refreshVocab()
    }

    fun onBatteryChanged(level: Int, charging: Boolean) {
        if (initialized) NativeEngine.nativeSetBattery(level, charging)
    }

    fun selectTab(tab: AppTab) {
        if (tab == AppTab.READER && _ui.value.reader.book == null) {
            val first = _ui.value.books.firstOrNull()
            if (first != null) {
                openBook(first.id)
                return
            } else {
                showToast("Adicione um PDF para começar a leitura")
                return
            }
        }
        _ui.update { it.copy(tab = tab) }
        if (tab == AppTab.LIBRARY) refreshBooks()
        if (tab == AppTab.VOCABULARY) refreshVocab()
    }

    fun setSearchQuery(q: String) {
        _ui.update { it.copy(searchQuery = q) }
    }

    fun importBook(fd: Int, uri: String, displayName: String, openImmediately: Boolean = true) {
        viewModelScope.launch(Dispatchers.IO) {
            val raw = NativeEngine.nativeImportBook(fd, uri, displayName)
            val o = runCatching { JSONObject(raw) }.getOrNull()
            if (o == null || o.has("error")) {
                showToast(o?.optString("error") ?: "Não foi possível abrir o PDF")
                return@launch
            }
            val book = NativeEngine.parseBook(o)
            refreshBooksInternal()
            ensureCover(book)
            if (openImmediately) {
                openBookInternal(book.id, forcePdf = uri.startsWith("file://"))
            }
        }
    }

    fun openBook(bookId: Long) {
        viewModelScope.launch(Dispatchers.IO) {
            openBookInternal(bookId, forcePdf = false)
        }
    }

    private suspend fun openBookInternal(bookId: Long, forcePdf: Boolean) {
        val raw = NativeEngine.nativeOpenBook(bookId)
        val o = runCatching { JSONObject(raw) }.getOrNull()
        if (o == null || o.has("error")) {
            showToast(o?.optString("error") ?: "Erro ao abrir livro")
            return
        }
        val book = NativeEngine.parseBook(o)
        val mode = if (forcePdf) "pdf" else book.viewMode.ifBlank { "pdf" }
        _ui.update {
            it.copy(
                tab = AppTab.READER,
                reader = ReaderUiState(
                    book = book,
                    page = book.lastPage.coerceIn(0, (book.pageCount - 1).coerceAtLeast(0)),
                    viewMode = mode,
                    loading = true,
                ),
            )
        }
        loadCurrentPage()
    }

    fun closeReaderToLibrary() {
        speaker.stop()
        _ui.update { it.copy(tab = AppTab.LIBRARY, reader = it.reader.copy(activeWord = null)) }
        refreshBooks()
    }

    fun goToPage(targetPage: Int, direction: Int = 0) {
        val book = _ui.value.reader.book ?: return
        val maxPage = (book.pageCount - 1).coerceAtLeast(0)
        val clamped = targetPage.coerceIn(0, maxPage)
        if (clamped == _ui.value.reader.page) return
        speaker.stop()
        _ui.update {
            it.copy(
                reader = it.reader.copy(
                    page = clamped,
                    activeWord = null,
                    activeWordSpan = null,
                    activeSegmentId = null,
                    pageTurnDirection = direction,
                    loading = true,
                ),
            )
        }
        viewModelScope.launch(Dispatchers.IO) {
            NativeEngine.nativeSetCurrentPage(book.id, clamped)
            loadCurrentPage()
        }
    }

    fun setViewMode(mode: String) {
        val book = _ui.value.reader.book ?: return
        if (_ui.value.reader.viewMode == mode) return
        _ui.update {
            it.copy(
                reader = it.reader.copy(
                    viewMode = mode,
                    activeWord = null,
                    activeWordSpan = null,
                    loading = true,
                ),
            )
        }
        viewModelScope.launch(Dispatchers.IO) {
            NativeEngine.nativeSetViewMode(book.id, mode)
            loadCurrentPage()
        }
    }

    fun setRenderViewportWidth(widthPx: Int) {
        val clamped = widthPx.coerceIn(480, 1800)
        if (kotlin.math.abs(clamped - lastRenderWidthPx) >= 48) {
            lastRenderWidthPx = clamped
            if (_ui.value.reader.book != null && _ui.value.reader.viewMode == "pdf") {
                viewModelScope.launch(Dispatchers.IO) { loadCurrentPage() }
            }
        }
    }

    private suspend fun loadCurrentPage() = withContext(Dispatchers.IO) {
        val state = _ui.value
        val book = state.reader.book ?: return@withContext
        val page = state.reader.page
        val prefs = state.prefs

        if (state.reader.viewMode == "pdf") {
            val bounds = NativeEngine.nativeGetPageBounds(book.id, page, prefs.autoCrop)
            val cropW = (bounds[2] - bounds[0]).coerceAtLeast(1f)
            val cropH = (bounds[3] - bounds[1]).coerceAtLeast(1f)
            val targetW = lastRenderWidthPx.coerceIn(600, 1600)
            val targetH = ((targetW.toFloat() * cropH / cropW).roundToInt()).coerceIn(64, 3200)
            val bmp = Bitmap.createBitmap(targetW, targetH, Bitmap.Config.ARGB_8888)
            val rawMeta = NativeEngine.nativeRenderPdfPage(
                bookId = book.id,
                page = page,
                widthPx = targetW,
                theme = prefs.theme.nativeId,
                contrast = prefs.contrast,
                thicken = prefs.thicken,
                whiten = prefs.whiten,
                autoCrop = prefs.autoCrop,
                bitmapOut = bmp,
            )
            val meta = NativeEngine.parsePdfPageMeta(rawMeta)
            if (meta != null) {
                val img = bmp.asImageBitmap()
                _ui.update {
                    if (it.reader.book?.id == book.id && it.reader.page == page) {
                        it.copy(reader = it.reader.copy(pdfBitmap = img, pdfMeta = meta, loading = false))
                    } else {
                        it
                    }
                }
            } else {
                bmp.recycle()
                _ui.update { it.copy(reader = it.reader.copy(loading = false)) }
            }
        } else {
            val raw = NativeEngine.nativeGetEditorialPage(book.id, page)
            val ed = NativeEngine.parseEditorialPage(raw)
            // Em Editorial PT, prioriza a tradução dos segmentos faltantes da página atual.
            if (ed != null && state.reader.viewMode == "editorial_pt") {
                val missing = ed.paragraphs.flatMap { it.segments }
                    .filter { it.kind == "text" && it.textPt == null }
                    .map { it.id }
                    .toLongArray()
                if (missing.isNotEmpty()) NativeEngine.nativeTranslateUrgent(missing)
            }
            _ui.update {
                if (it.reader.book?.id == book.id && it.reader.page == page) {
                    it.copy(reader = it.reader.copy(editorial = ed, loading = false))
                } else {
                    it
                }
            }
        }
    }

    fun lookupWord(
        segmentId: Long,
        word: String,
        phrase: String = "",
        spanRect: br.leitor.engine.RectFDto? = null,
    ) {
        val book = _ui.value.reader.book ?: return
        val page = _ui.value.reader.page
        viewModelScope.launch(Dispatchers.IO) {
            val t0 = System.nanoTime()
            val raw = NativeEngine.nativeLookupWord(book.id, page, segmentId, word, phrase)
            val card = NativeEngine.parseWordCard(raw) ?: return@launch
            val ms = (System.nanoTime() - t0) / 1_000_000.0
            Log.i("leitor", "CARD word=${card.word}")
            Log.i("leitor", "CARD_MS ${"%.1f".format(ms)}")
            _ui.update {
                it.copy(
                    reader = it.reader.copy(
                        activeWord = card,
                        activeWordSpan = spanRect,
                        activeSegmentId = segmentId,
                    ),
                )
            }
        }
    }

    fun dismissWordCard() {
        _ui.update {
            it.copy(reader = it.reader.copy(activeWord = null, activeWordSpan = null, activeSegmentId = null))
        }
    }

    fun saveActiveWordToVocab() {
        val card = _ui.value.reader.activeWord ?: return
        val book = _ui.value.reader.book ?: return
        viewModelScope.launch(Dispatchers.IO) {
            val payload = JSONObject().apply {
                put("term", card.lemma.ifBlank { card.word })
                put("surface", card.word)
                put("pos", card.pos)
                put("translations", card.translations)
                put("definition", card.definition)
                put("contextEn", card.contextEn)
                put("contextPt", card.contextPt)
                put("bookId", book.id)
                put("bookTitle", book.title)
                put("page", card.page)
            }.toString()
            val id = NativeEngine.nativeSaveVocab(payload)
            if (id > 0) {
                _ui.update {
                    it.copy(
                        reader = it.reader.copy(activeWord = it.reader.activeWord?.copy(savedId = id)),
                    )
                }
                refreshVocab()
            }
        }
    }

    fun requestOcrForCurrentPage() {
        val book = _ui.value.reader.book ?: return
        val page = _ui.value.reader.page
        NativeEngine.nativeRequestOcr(book.id, page)
        showToast("OCR em andamento para a página ${page + 1}…")
    }

    fun deleteBook(bookId: Long) {
        viewModelScope.launch(Dispatchers.IO) {
            NativeEngine.nativeDeleteBook(bookId)
            coverRepo.invalidate(bookId)
            _ui.update { st ->
                val clearedReader = if (st.reader.book?.id == bookId) ReaderUiState() else st.reader
                st.copy(covers = st.covers - bookId, reader = clearedReader)
            }
            refreshBooksInternal()
        }
    }

    fun updateBookMeta(bookId: Long, title: String, author: String) {
        viewModelScope.launch(Dispatchers.IO) {
            NativeEngine.nativeUpdateBookMeta(bookId, title, author)
            refreshBooksInternal()
            val updated = _ui.value.books.find { it.id == bookId }
            if (updated != null && updated.coverKind != "pdf") {
                ensureCover(updated, forceRefresh = true)
            }
        }
    }

    fun refreshCover(book: BookDto) {
        viewModelScope.launch(Dispatchers.IO) {
            coverRepo.invalidate(book.id)
            ensureCover(book, forceRefresh = true)
            refreshBooksInternal()
        }
    }

    fun refreshAllMissingCovers() {
        viewModelScope.launch(Dispatchers.IO) {
            val books = _ui.value.books
            var count = 0
            for (b in books) {
                if (b.coverKind != "pdf") {
                    coverRepo.invalidate(b.id)
                    ensureCover(b, forceRefresh = true)
                    count++
                }
            }
            refreshBooksInternal()
            showToast("Capas atualizadas ($count)")
        }
    }

    fun setVocabMode(mode: String) {
        _ui.update { it.copy(vocabMode = mode) }
        refreshVocab()
    }

    fun setVocabQuery(query: String) {
        _ui.update { it.copy(vocabQuery = query) }
        refreshVocab()
    }

    fun reviewVocab(id: Long, rating: Int) {
        viewModelScope.launch(Dispatchers.IO) {
            NativeEngine.nativeReviewVocab(id, rating)
            refreshVocabInternal()
        }
    }

    fun deleteVocab(id: Long) {
        viewModelScope.launch(Dispatchers.IO) {
            NativeEngine.nativeDeleteVocab(id)
            refreshVocabInternal()
        }
    }

    fun updatePrefs(transform: (ReaderPrefs) -> ReaderPrefs) {
        val old = _ui.value.prefs
        val updated = transform(old)
        _ui.update { it.copy(prefs = updated) }
        savePrefs(updated)
        if (old.batteryGuard != updated.batteryGuard) {
            NativeEngine.nativeSetBatteryGuard(updated.batteryGuard)
        }
        val needsRerender = old.theme != updated.theme ||
            old.contrast != updated.contrast ||
            old.thicken != updated.thicken ||
            old.whiten != updated.whiten ||
            old.autoCrop != updated.autoCrop
        if (needsRerender && _ui.value.reader.book != null && _ui.value.reader.viewMode == "pdf") {
            viewModelScope.launch(Dispatchers.IO) { loadCurrentPage() }
        }
    }

    fun cycleTheme() {
        val entries = ReaderThemeMode.entries
        val next = entries[(entries.indexOf(_ui.value.prefs.theme) + 1) % entries.size]
        updatePrefs { it.copy(theme = next) }
    }

    fun showToast(msg: String) {
        _ui.update { it.copy(toast = msg) }
    }

    fun clearToast() {
        _ui.update { it.copy(toast = null) }
    }

    fun refreshBooks() {
        viewModelScope.launch(Dispatchers.IO) { refreshBooksInternal() }
    }

    private suspend fun refreshBooksInternal() {
        val books = NativeEngine.listBooksParsed()
        _ui.update { it.copy(books = books) }
        for (b in books) {
            if (_ui.value.covers[b.id] == null) {
                viewModelScope.launch(Dispatchers.IO) { ensureCover(b, forceRefresh = false) }
            }
        }
    }

    private suspend fun ensureCover(book: BookDto, forceRefresh: Boolean = false) {
        val img = coverRepo.loadOrCreateCover(book, forceRefresh = forceRefresh)
        _ui.update { it.copy(covers = it.covers + (book.id to img)) }
    }

    fun refreshVocab() {
        viewModelScope.launch(Dispatchers.IO) { refreshVocabInternal() }
    }

    private fun refreshVocabInternal() {
        val st = _ui.value
        val raw = NativeEngine.nativeListVocab(st.vocabMode, st.vocabQuery)
        val parsed = NativeEngine.parseVocabList(raw)
        _ui.update { it.copy(vocab = parsed) }
    }

    private fun handleNativeEvent(json: String) {
        val o = runCatching { JSONObject(json) }.getOrNull() ?: return
        when (o.optString("type")) {
            "assets_ready" -> _ui.update { it.copy(assetsReady = true) }
            "toast" -> showToast(o.optString("message"))
            "progress" -> if (_ui.value.tab == AppTab.LIBRARY) refreshBooks()
            "cover_ready", "cover_needed" -> {
                val bookId = o.optLong("bookId", -1L)
                if (bookId > 0) {
                    viewModelScope.launch(Dispatchers.IO) {
                        coverRepo.invalidate(bookId)
                        val b = NativeEngine.listBooksParsed().find { it.id == bookId } ?: return@launch
                        ensureCover(b, forceRefresh = false)
                        _ui.update { it.copy(books = NativeEngine.listBooksParsed()) }
                    }
                }
            }

            "page_ready" -> {
                val r = _ui.value.reader
                if (r.book?.id == o.optLong("bookId") && r.page == o.optInt("page")) {
                    viewModelScope.launch(Dispatchers.IO) { loadCurrentPage() }
                }
            }

            "translated" -> {
                val r = _ui.value.reader
                if (r.book?.id == o.optLong("bookId") && r.page == o.optInt("page")) {
                    viewModelScope.launch(Dispatchers.IO) {
                        if (r.viewMode == "editorial_pt") loadCurrentPage()
                        val card = r.activeWord
                        if (card != null && card.pendingSegmentId > 0) {
                            val raw = NativeEngine.nativeLookupWord(
                                r.book.id,
                                r.page,
                                card.pendingSegmentId,
                                card.word,
                                "",
                            )
                            NativeEngine.parseWordCard(raw)?.let { refreshed ->
                                _ui.update { st ->
                                    st.copy(reader = st.reader.copy(activeWord = refreshed))
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    private fun loadPrefs(): ReaderPrefs {
        val themeName = prefsStore.getString("theme", ReaderThemeMode.LUMINA.name)
        val theme = runCatching { ReaderThemeMode.valueOf(themeName ?: "") }.getOrDefault(ReaderThemeMode.LUMINA)
        return ReaderPrefs(
            theme = theme,
            fontSizeSp = prefsStore.getInt("fontSizeSp", 19),
            twoColumnsLandscape = prefsStore.getBoolean("twoCols", true),
            contrast = prefsStore.getInt("contrast", 0),
            thicken = prefsStore.getBoolean("thicken", false),
            whiten = prefsStore.getBoolean("whiten", false),
            autoCrop = prefsStore.getBoolean("autoCrop", true),
            batteryGuard = prefsStore.getBoolean("batteryGuard", true),
        )
    }

    private fun savePrefs(p: ReaderPrefs) {
        prefsStore.edit()
            .putString("theme", p.theme.name)
            .putInt("fontSizeSp", p.fontSizeSp)
            .putBoolean("twoCols", p.twoColumnsLandscape)
            .putInt("contrast", p.contrast)
            .putBoolean("thicken", p.thicken)
            .putBoolean("whiten", p.whiten)
            .putBoolean("autoCrop", p.autoCrop)
            .putBoolean("batteryGuard", p.batteryGuard)
            .apply()
    }

    override fun onCleared() {
        speaker.shutdown()
        super.onCleared()
    }
}

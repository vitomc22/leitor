package br.leitor.engine

import android.graphics.Bitmap
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject

/** Callback recebido pelas threads nativas Rust. */
interface EngineBridge {
    fun openFd(uri: String): Int
    fun onNativeEvent(json: String)
    fun onServiceState(title: String, pct: Int, state: Int)
}

object NativeEngine {
    init {
        System.loadLibrary("leitor")
    }

    external fun nativeInit(bridge: EngineBridge, filesDir: String, externalDir: String): String
    external fun nativeSetAssetsReady(ready: Boolean)
    external fun nativeSetBattery(level: Int, charging: Boolean)
    external fun nativeSetBatteryGuard(enabled: Boolean)
    external fun nativeImportBook(fd: Int, uri: String, displayName: String): String
    external fun nativeListBooks(): String
    external fun nativeOpenBook(bookId: Long): String
    external fun nativeDeleteBook(bookId: Long)
    external fun nativeUpdateBookMeta(bookId: Long, title: String, author: String)
    external fun nativeGetCover(bookId: Long): ByteArray?
    external fun nativeSetCover(bookId: Long, bytes: ByteArray, kind: String)
    external fun nativeSetCurrentPage(bookId: Long, page: Int)
    external fun nativeSetViewMode(bookId: Long, mode: String)
    external fun nativeGetPageBounds(bookId: Long, page: Int, autoCrop: Boolean): FloatArray
    external fun nativeRenderPdfPage(
        bookId: Long,
        page: Int,
        widthPx: Int,
        theme: Int,
        contrast: Int,
        thicken: Boolean,
        whiten: Boolean,
        autoCrop: Boolean,
        bitmapOut: Bitmap,
    ): String

    external fun nativeRenderPdfCropPng(
        bookId: Long,
        page: Int,
        x0: Float,
        y0: Float,
        x1: Float,
        y1: Float,
        widthPx: Int,
        theme: Int,
    ): ByteArray?

    external fun nativeGetEditorialPage(bookId: Long, page: Int): String
    external fun nativeLookupWord(bookId: Long, page: Int, segmentId: Long, word: String, phrase: String): String
    external fun nativeTranslateUrgent(segmentIds: LongArray)
    external fun nativeRequestOcr(bookId: Long, page: Int)
    external fun nativeSaveVocab(payload: String): Long
    external fun nativeDeleteVocab(id: Long)
    external fun nativeListVocab(mode: String, query: String): String
    external fun nativeReviewVocab(id: Long, rating: Int): String

    fun listBooksParsed(): List<BookDto> {
        val raw = nativeListBooks()
        return runCatching {
            val arr = JSONArray(raw)
            List(arr.length()) { parseBook(arr.getJSONObject(it)) }
        }.onFailure { Log.e("leitor", "parse books: $it") }.getOrDefault(emptyList())
    }

    fun parseBook(o: JSONObject): BookDto = BookDto(
        id = o.optLong("id"),
        title = o.optString("title"),
        author = o.optString("author"),
        uri = o.optString("uri"),
        pageCount = o.optInt("pageCount"),
        lastPage = o.optInt("lastPage"),
        viewMode = o.optString("viewMode", "pdf"),
        status = o.optString("status", "preparing"),
        coverKind = o.optString("coverKind", "none"),
        hasCover = o.optBoolean("hasCover", false),
        readPct = o.optInt("readPct", 0),
        translatePct = o.optInt("translatePct", 0),
        openedAt = o.optLong("openedAt", 0L),
    )

    fun parsePdfPageMeta(raw: String): PdfPageMeta? {
        val o = runCatching { JSONObject(raw) }.getOrNull() ?: return null
        if (o.has("error")) {
            Log.e("leitor", "renderPdfPage error: ${o.optString("error")}")
            return null
        }
        val cropArr = o.optJSONArray("crop")
        val crop = RectFDto(
            cropArr?.optDouble(0)?.toFloat() ?: 0f,
            cropArr?.optDouble(1)?.toFloat() ?: 0f,
            cropArr?.optDouble(2)?.toFloat() ?: o.optDouble("pageW", 595.0).toFloat(),
            cropArr?.optDouble(3)?.toFloat() ?: o.optDouble("pageH", 842.0).toFloat(),
        )
        val saved = buildSet {
            val arr = o.optJSONArray("savedWords")
            if (arr != null) for (i in 0 until arr.length()) add(arr.optString(i))
        }
        val segsArr = o.optJSONArray("segments") ?: JSONArray()
        val segs = List(segsArr.length()) { idx ->
            val s = segsArr.getJSONObject(idx)
            val b = s.optJSONArray("bbox")
            val spArr = s.optJSONArray("spans") ?: JSONArray()
            val spans = List(spArr.length()) { j ->
                val sp = spArr.getJSONArray(j)
                WordSpanDto(
                    start = sp.optInt(0),
                    end = sp.optInt(1),
                    x0 = sp.optDouble(2).toFloat(),
                    y0 = sp.optDouble(3).toFloat(),
                    x1 = sp.optDouble(4).toFloat(),
                    y1 = sp.optDouble(5).toFloat(),
                )
            }
            SegmentDto(
                id = s.optLong("id"),
                para = s.optInt("para"),
                kind = s.optString("kind", "text"),
                textEn = s.optString("textEn"),
                textPt = s.takeIf { !it.isNull("textPt") }?.optString("textPt"),
                bbox = RectFDto(
                    b?.optDouble(0)?.toFloat() ?: 0f,
                    b?.optDouble(1)?.toFloat() ?: 0f,
                    b?.optDouble(2)?.toFloat() ?: 0f,
                    b?.optDouble(3)?.toFloat() ?: 0f,
                ),
                spans = spans,
            )
        }
        return PdfPageMeta(
            w = o.optInt("w"),
            h = o.optInt("h"),
            pageW = o.optDouble("pageW").toFloat(),
            pageH = o.optDouble("pageH").toFloat(),
            crop = crop,
            scale = o.optDouble("scale", 1.0).toFloat(),
            needsOcr = o.optBoolean("needsOcr", false),
            textState = o.optString("textState", "pending"),
            savedWords = saved,
            segments = segs,
        )
    }

    fun parseEditorialPage(raw: String): EditorialPageDto? {
        val o = runCatching { JSONObject(raw) }.getOrNull() ?: return null
        if (o.has("error")) return null
        val saved = buildSet {
            val arr = o.optJSONArray("savedWords")
            if (arr != null) for (i in 0 until arr.length()) add(arr.optString(i))
        }
        val pArr = o.optJSONArray("paragraphs") ?: JSONArray()
        val paras = List(pArr.length()) { i ->
            val p = pArr.getJSONObject(i)
            val sArr = p.optJSONArray("segments") ?: JSONArray()
            val segs = List(sArr.length()) { j ->
                val s = sArr.getJSONObject(j)
                val b = s.optJSONArray("bbox")
                SegmentDto(
                    id = s.optLong("id"),
                    para = p.optInt("para"),
                    kind = s.optString("kind", "text"),
                    textEn = s.optString("textEn"),
                    textPt = s.takeIf { !it.isNull("textPt") }?.optString("textPt"),
                    bbox = RectFDto(
                        b?.optDouble(0)?.toFloat() ?: 0f,
                        b?.optDouble(1)?.toFloat() ?: 0f,
                        b?.optDouble(2)?.toFloat() ?: 0f,
                        b?.optDouble(3)?.toFloat() ?: 0f,
                    ),
                    spans = emptyList(),
                )
            }
            EditorialParagraphDto(para = p.optInt("para"), segments = segs)
        }
        return EditorialPageDto(
            page = o.optInt("page"),
            pageCount = o.optInt("pageCount"),
            needsOcr = o.optBoolean("needsOcr"),
            textState = o.optString("textState", "pending"),
            savedWords = saved,
            paragraphs = paras,
        )
    }

    fun parseWordCard(raw: String): WordCardDto? {
        val o = runCatching { JSONObject(raw) }.getOrNull() ?: return null
        if (o.has("error")) return null
        val exArr = o.optJSONArray("examples") ?: JSONArray()
        val occArr = o.optJSONArray("occurrences") ?: JSONArray()
        return WordCardDto(
            word = o.optString("word"),
            lemma = o.optString("lemma"),
            pos = o.optString("pos"),
            posLine = o.optString("posLine"),
            translations = o.optString("translations"),
            definition = o.optString("definition"),
            definitionLabel = o.optString("definitionLabel"),
            contextEn = o.optString("contextEn"),
            contextPt = o.optString("contextPt"),
            pendingSegmentId = o.optLong("pendingSegmentId", 0L),
            page = o.optInt("page"),
            bookId = o.optLong("bookId"),
            savedId = if (o.isNull("savedId")) null else o.optLong("savedId"),
            examples = List(exArr.length()) {
                val e = exArr.getJSONObject(it)
                e.optString("en") to e.optString("pt")
            },
            occurrences = List(occArr.length()) {
                val e = occArr.getJSONObject(it)
                e.optString("en") to e.optString("pt")
            },
        )
    }

    fun parseVocabList(raw: String): VocabListDto {
        val o = runCatching { JSONObject(raw) }.getOrNull() ?: return VocabListDto()
        val arr = o.optJSONArray("items") ?: JSONArray()
        val items = List(arr.length()) { i ->
            val v = arr.getJSONObject(i)
            val iv = v.optJSONArray("intervals") ?: JSONArray()
            VocabDto(
                id = v.optLong("id"),
                term = v.optString("term"),
                surface = v.optString("surface"),
                pos = v.optString("pos"),
                translations = v.optString("translations"),
                definition = v.optString("definition"),
                contextEn = v.optString("contextEn"),
                contextPt = v.optString("contextPt"),
                bookId = if (v.isNull("bookId")) null else v.optLong("bookId"),
                bookTitle = v.optString("bookTitle"),
                page = v.optInt("page"),
                dueLabel = v.optString("dueLabel"),
                intervals = List(iv.length()) { iv.optString(it) },
            )
        }
        return VocabListDto(
            dueCount = o.optInt("dueCount"),
            totalCount = o.optInt("totalCount"),
            items = items,
        )
    }
}

data class BookDto(
    val id: Long,
    val title: String,
    val author: String,
    val uri: String,
    val pageCount: Int,
    val lastPage: Int,
    val viewMode: String,
    val status: String,
    val coverKind: String,
    val hasCover: Boolean,
    val readPct: Int,
    val translatePct: Int,
    val openedAt: Long,
)

data class RectFDto(val x0: Float, val y0: Float, val x1: Float, val y1: Float) {
    val width: Float get() = (x1 - x0).coerceAtLeast(0f)
    val height: Float get() = (y1 - y0).coerceAtLeast(0f)
    fun distTo(px: Float, py: Float): Float {
        val dx = when {
            px < x0 -> x0 - px
            px > x1 -> px - x1
            else -> 0f
        }
        val dy = when {
            py < y0 -> y0 - py
            py > y1 -> py - y1
            else -> 0f
        }
        return kotlin.math.hypot(dx, dy)
    }
}

data class WordSpanDto(
    val start: Int,
    val end: Int,
    val x0: Float,
    val y0: Float,
    val x1: Float,
    val y1: Float,
) {
    val rect: RectFDto get() = RectFDto(x0, y0, x1, y1)
}

data class SegmentDto(
    val id: Long,
    val para: Int,
    val kind: String,
    val textEn: String,
    val textPt: String?,
    val bbox: RectFDto,
    val spans: List<WordSpanDto>,
)

data class PdfPageMeta(
    val w: Int,
    val h: Int,
    val pageW: Float,
    val pageH: Float,
    val crop: RectFDto,
    val scale: Float,
    val needsOcr: Boolean,
    val textState: String,
    val savedWords: Set<String>,
    val segments: List<SegmentDto>,
)

data class EditorialParagraphDto(
    val para: Int,
    val segments: List<SegmentDto>,
)

data class EditorialPageDto(
    val page: Int,
    val pageCount: Int,
    val needsOcr: Boolean,
    val textState: String,
    val savedWords: Set<String>,
    val paragraphs: List<EditorialParagraphDto>,
)

data class WordCardDto(
    val word: String,
    val lemma: String,
    val pos: String,
    val posLine: String,
    val translations: String,
    val definition: String,
    val definitionLabel: String,
    val contextEn: String,
    val contextPt: String,
    val pendingSegmentId: Long,
    val page: Int,
    val bookId: Long,
    val savedId: Long?,
    val examples: List<Pair<String, String>>,
    val occurrences: List<Pair<String, String>>,
)

data class VocabDto(
    val id: Long,
    val term: String,
    val surface: String,
    val pos: String,
    val translations: String,
    val definition: String,
    val contextEn: String,
    val contextPt: String,
    val bookId: Long?,
    val bookTitle: String,
    val page: Int,
    val dueLabel: String,
    val intervals: List<String>,
)

data class VocabListDto(
    val dueCount: Int = 0,
    val totalCount: Int = 0,
    val items: List<VocabDto> = emptyList(),
)

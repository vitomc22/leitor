package br.leitor.cover

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Matrix
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.util.Log
import android.util.LruCache
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import br.leitor.engine.BookDto
import br.leitor.engine.NativeEngine
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

/** Helpers puros para limpeza de título/autor e URLs de busca (testáveis em JVM). */
object CoverQueryHelper {
    fun cleanForSearch(raw: String): String = raw
        .replace('_', ' ')
        .replace(Regex("\\[[^\\]]*]"), " ")
        .replace(Regex("\\([^)]*\\)"), " ")
        .replace(Regex("(?i)\\b(pdf|epub|edition|ed\\.?|vol\\.?\\s*\\d+|v\\d+)\\b"), " ")
        .replace(Regex("\\s+"), " ")
        .trim()

    fun openLibrarySearchUrl(title: String, author: String): String {
        val t = URLEncoder.encode(cleanForSearch(title), "UTF-8")
        val a = cleanForSearch(author)
        return if (a.isNotEmpty()) {
            "https://openlibrary.org/search.json?title=$t&author=${URLEncoder.encode(a, "UTF-8")}&limit=5"
        } else {
            "https://openlibrary.org/search.json?q=$t&limit=5"
        }
    }

    fun googleBooksSearchUrl(title: String, author: String): String {
        val t = cleanForSearch(title)
        val a = cleanForSearch(author)
        val q = if (a.isNotEmpty()) "intitle:$t inauthor:$a" else "intitle:$t"
        return "https://www.googleapis.com/books/v1/volumes?q=${URLEncoder.encode(q, "UTF-8")}&maxResults=5"
    }
}

/**
 * Pipeline de capas:
 * 1. Usa capa embutida do PDF se já existir em SQLite (`pdf`, `remote` ou `generated`).
 * 2. Se ausente (`none`/`missing`):
 *    - Se online, busca capa na Open Library e depois no Google Books, validando dimensões >= 100×140 e salvando em cache local PNG.
 *    - Se offline ou nada encontrado, gera e persiste capa hardcover minimalista no estilo do protótipo Stitch.
 */
class CoverRepository(private val context: Context) {
    private val cache = LruCache<Long, ImageBitmap>(28)

    fun getCached(bookId: Long): ImageBitmap? = cache.get(bookId)

    fun invalidate(bookId: Long) {
        cache.remove(bookId)
    }

    suspend fun loadOrCreateCover(book: BookDto, forceRefresh: Boolean = false): ImageBitmap = withContext(Dispatchers.IO) {
        if (!forceRefresh) {
            cache.get(book.id)?.let { return@withContext it }
            val existing = NativeEngine.nativeGetCover(book.id)
            if (existing != null && existing.isNotEmpty()) {
                val bmp = BitmapFactory.decodeByteArray(existing, 0, existing.size)
                if (bmp != null) {
                    val img = bmp.asImageBitmap()
                    cache.put(book.id, img)
                    return@withContext img
                }
            }
        }

        // Tenta busca online quando conectado e o livro não tem capa real do PDF.
        if (book.coverKind != "pdf" && isOnline()) {
            val remotePng = fetchRemoteCoverPng(book.title, book.author)
            if (remotePng != null) {
                NativeEngine.nativeSetCover(book.id, remotePng, "remote")
                val bmp = BitmapFactory.decodeByteArray(remotePng, 0, remotePng.size)
                if (bmp != null) {
                    val img = bmp.asImageBitmap()
                    cache.put(book.id, img)
                    return@withContext img
                }
            }
        }

        // Fallback imediato e offline: capa hardcover editorial no estilo do protótipo.
        val generated = EditorialCoverGenerator.generatePngBytes(context, book.title, book.author)
        NativeEngine.nativeSetCover(book.id, generated, "generated")
        val bmp = BitmapFactory.decodeByteArray(generated, 0, generated.size)
        val img = bmp.asImageBitmap()
        cache.put(book.id, img)
        img
    }

    private fun isOnline(): Boolean {
        val cm = context.getSystemService(ConnectivityManager::class.java) ?: return false
        val net = cm.activeNetwork ?: return false
        val caps = cm.getNetworkCapabilities(net) ?: return false
        return caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
    }

    private fun fetchRemoteCoverPng(title: String, author: String): ByteArray? {
        if (CoverQueryHelper.cleanForSearch(title).length < 2) return null
        // 1. Open Library
        fetchOpenLibraryCover(title, author)?.let { return it }
        // 2. Google Books
        fetchGoogleBooksCover(title, author)?.let { return it }
        return null
    }

    private fun fetchOpenLibraryCover(title: String, author: String): ByteArray? {
        return runCatching {
            val json = httpGetString(CoverQueryHelper.openLibrarySearchUrl(title, author)) ?: return null
            val docs = JSONObject(json).optJSONArray("docs") ?: return null
            for (i in 0 until docs.length()) {
                val coverId = docs.getJSONObject(i).optLong("cover_i", -1L)
                if (coverId > 0) {
                    val imgBytes = httpGetBytes("https://covers.openlibrary.org/b/id/$coverId-L.jpg")
                    normalizeCoverPng(imgBytes)?.let { return it }
                }
            }
            null
        }.onFailure { Log.d("leitor", "OpenLibrary cover skip: ${it.message}") }.getOrNull()
    }

    private fun fetchGoogleBooksCover(title: String, author: String): ByteArray? {
        return runCatching {
            val json = httpGetString(CoverQueryHelper.googleBooksSearchUrl(title, author)) ?: return null
            val items = JSONObject(json).optJSONArray("items") ?: return null
            for (i in 0 until items.length()) {
                val info = items.getJSONObject(i).optJSONObject("volumeInfo") ?: continue
                val links = info.optJSONObject("imageLinks") ?: continue
                val rawUrl = links.optString("thumbnail").ifBlank { links.optString("smallThumbnail") }
                if (rawUrl.isNotBlank()) {
                    val httpsUrl = rawUrl.replace("http://", "https://").replace("zoom=1", "zoom=2")
                    val imgBytes = httpGetBytes(httpsUrl)
                    normalizeCoverPng(imgBytes)?.let { return it }
                }
            }
            null
        }.onFailure { Log.d("leitor", "GoogleBooks cover skip: ${it.message}") }.getOrNull()
    }

    private fun normalizeCoverPng(raw: ByteArray?): ByteArray? {
        if (raw == null || raw.size < 1024) return null
        val src = BitmapFactory.decodeByteArray(raw, 0, raw.size) ?: return null
        if (src.width < 100 || src.height < 140) {
            src.recycle()
            return null
        }
        val targetW = 480
        val targetH = 720
        val outBmp = Bitmap.createBitmap(targetW, targetH, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(outBmp)
        val scale = maxOf(targetW.toFloat() / src.width, targetH.toFloat() / src.height)
        val dx = (targetW - src.width * scale) / 2f
        val dy = (targetH - src.height * scale) / 2f
        val matrix = Matrix().apply {
            setScale(scale, scale)
            postTranslate(dx, dy)
        }
        canvas.drawBitmap(src, matrix, null)
        src.recycle()
        val out = ByteArrayOutputStream()
        outBmp.compress(Bitmap.CompressFormat.PNG, 100, out)
        outBmp.recycle()
        return out.toByteArray()
    }

    private fun httpGetString(url: String): String? = httpGetBytes(url)?.toString(Charsets.UTF_8)

    private fun httpGetBytes(url: String): ByteArray? {
        val conn = (URL(url).openConnection() as HttpURLConnection).apply {
            connectTimeout = 4000
            readTimeout = 4500
            instanceFollowRedirects = true
            setRequestProperty("User-Agent", "LuminaReader/0.2 (Android)")
        }
        return try {
            if (conn.responseCode in 200..299) conn.inputStream.use { it.readBytes() } else null
        } finally {
            conn.disconnect()
        }
    }
}

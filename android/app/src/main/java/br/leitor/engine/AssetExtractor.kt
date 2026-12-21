package br.leitor.engine

import android.content.Context
import android.util.Log
import java.io.File

/** Copia modelos Bergamot, dicionário SQLite e OCR dos assets do APK para filesDir uma única vez. */
object AssetExtractor {
    private val ASSETS = listOf(
        "model/model.enpt.intgemm.alphas.bin",
        "model/vocab.enpt.spm",
        "model/lex.50.50.enpt.s2t.bin",
        "lexicon.sqlite",
        "ocr/text-detection.onnx",
        "ocr/text-recognition.onnx",
    )

    fun extractAll(context: Context) {
        val am = context.assets
        val root = context.filesDir
        val buf = ByteArray(1 shl 18)
        for (rel in ASSETS) {
            val dst = File(root, rel)
            val expectedLen = runCatching { am.openFd(rel).use { it.length } }.getOrElse { -1L }
            if (dst.exists() && expectedLen > 0 && dst.length() == expectedLen) continue
            val input = runCatching { am.open(rel) }.getOrNull() ?: continue
            dst.parentFile?.mkdirs()
            val tmp = File(dst.parentFile, "${dst.name}.part")
            input.use { src ->
                tmp.outputStream().use { out ->
                    while (true) {
                        val n = src.read(buf)
                        if (n <= 0) break
                        out.write(buf, 0, n)
                    }
                    out.fd.sync()
                }
            }
            if (!tmp.renameTo(dst)) {
                tmp.copyTo(dst, overwrite = true)
                tmp.delete()
            }
            Log.i("leitor", "asset pronto: $rel (${dst.length()} bytes)")
        }
    }
}

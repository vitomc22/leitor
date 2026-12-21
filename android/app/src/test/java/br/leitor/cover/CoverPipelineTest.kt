package br.leitor.cover

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class CoverPipelineTest {
    @Test
    fun cleansNoiseFromTitleForSearch() {
        assertEquals(
            "Project Hail Mary",
            CoverQueryHelper.cleanForSearch("Project_Hail_Mary [2021] (PDF Edition)"),
        )
        assertEquals(
            "Atomic Habits",
            CoverQueryHelper.cleanForSearch("Atomic_Habits_v2"),
        )
    }

    @Test
    fun buildsValidOpenLibraryAndGoogleBooksUrls() {
        val ol = CoverQueryHelper.openLibrarySearchUrl("1984", "George Orwell")
        assertTrue(ol.contains("title=1984"))
        assertTrue(ol.contains("author=George+Orwell"))

        val gb = CoverQueryHelper.googleBooksSearchUrl("Klara and the Sun", "Kazuo Ishiguro")
        assertTrue(gb.contains("googleapis.com/books/v1/volumes"))
        assertTrue(gb.contains("Klara"))
    }

    @Test
    fun editorialCoverPaletteAndMotifAreDeterministic() {
        val p1 = EditorialCoverGenerator.choosePaletteIndex("Project Hail Mary")
        val p2 = EditorialCoverGenerator.choosePaletteIndex("  project hail mary ")
        assertEquals(p1, p2)
        assertTrue(p1 in EditorialCoverGenerator.PALETTES.indices)

        val m1 = EditorialCoverGenerator.chooseMotif("1984")
        val m2 = EditorialCoverGenerator.chooseMotif("1984")
        assertEquals(m1, m2)
    }
}

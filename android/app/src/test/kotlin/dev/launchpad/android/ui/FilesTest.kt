package dev.launchpad.android.ui

import org.junit.Assert.assertEquals
import org.junit.Test

class FilesTest {
    private val files = listOf("README.md", "src/a.kt", "src/b/c.kt", "src/B.kt", "docs/x.md", "Zeta")

    @Test
    fun foldersFirstThenFilesByName() {
        assertEquals(listOf("docs/", "src/", "README.md", "Zeta"), entriesOf(files, ""))
        assertEquals(listOf("b/", "a.kt", "B.kt"), entriesOf(files, "src"))
        assertEquals(listOf("c.kt"), entriesOf(files, "src/b"))
        assertEquals(emptyList<String>(), entriesOf(files, "nope"))
    }
}

package dev.launchpad.android.data

import dev.launchpad.android.data.FolioDoc.Item
import dev.launchpad.android.data.FolioDoc.Part
import org.junit.Assert.assertEquals
import org.junit.Test

class FolioDocTest {
    private val page = """
        ---
        title: T
        ---
        Intro *text*.

        ## Plan {#plan}

        :::callout{tone=verdict} Verdict
        Ship it.
        :::

        ```roadmap
        waves: []
        ```
        Tail.
    """.trimIndent() + "\n"

    // The outline Home sends for this page (folio_split.rs).
    private val items = listOf(
        Item("heading", line = 6, level = 2, id = "plan", text = "Plan {#plan}"),
        Item("container", line = 8, end = 10, name = "callout", attrs = "{tone=verdict}", title = "Verdict"),
        Item("fence", line = 12, end = 14, lang = "roadmap", info = "roadmap"),
    )

    @Test
    fun cutsAPageAlongItsOutline() {
        val parts = FolioDoc.parse(page, items, frontEnd = 3)
        assertEquals(Part.Markdown("Intro *text*."), parts[0])
        assertEquals(Part.Heading(2, "plan", "Plan"), parts[1])
        val callout = parts[2] as Part.Container
        assertEquals("callout", callout.name)
        assertEquals("verdict", callout.attrs["tone"])
        assertEquals(listOf<Part>(Part.Markdown("Ship it.")), callout.parts)
        assertEquals(Part.Fence("roadmap", "roadmap", "waves: []", 12), parts[3])
        assertEquals(Part.Markdown("Tail."), parts[4])
        assertEquals(5, parts.size)
    }

    @Test
    fun anUnclosedBlockRunsToTheEnd() {
        val parts = FolioDoc.parse("a\n```chart\nx: 1\n", listOf(Item("fence", line = 2, end = 3, lang = "chart", closed = false)))
        assertEquals(listOf(Part.Markdown("a"), Part.Fence("chart", "", "x: 1", 2)), parts)
    }

    @Test
    fun readsAttributes() {
        assertEquals(mapOf("tone" to "warn", "open" to "", "id" to "x"), FolioDoc.attrs("{tone=warn open #x}"))
    }
}

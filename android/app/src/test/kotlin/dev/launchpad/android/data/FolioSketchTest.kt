package dev.launchpad.android.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FolioSketchTest {
    @Test
    fun prefixFollowsHome() {
        assertEquals("board/", sketchPrefix("board/", "sketches/x.html", "id"))
        assertEquals("plan:", sketchPrefix(null, "sketches/plan.html", "id"))
        assertEquals("kanban:", sketchPrefix("", null, "kanban"))
        assertEquals("sketch:", sketchPrefix(null, null, null))
    }

    @Test
    fun callsStayInTheirPrefix() {
        assertNull(refuseSketchCall("get", "plan:a", null, "plan:", false))
        assertNotNull(refuseSketchCall("get", "other:a", null, "plan:", false))
        assertNull(refuseSketchCall("list", "", null, "plan:", false))
        assertNotNull(refuseSketchCall("list", "other:", null, "plan:", false))
        assertNotNull(refuseSketchCall("get", "plan:a b", null, "plan:", false))
        assertNotNull(refuseSketchCall("set", "plan:a", "1", "plan:", true))
        assertNotNull(refuseSketchCall("set", "plan:a", null, "plan:", false))
        assertNotNull(refuseSketchCall("set", "plan:a", "\"" + "x".repeat(DATA_VALUE_MAX) + "\"", "plan:", false))
        assertNotNull(refuseSketchCall("eval", "plan:a", null, "plan:", false))
    }

    @Test
    fun budgetAllowsSixtyCallsEveryTenSeconds() {
        val b = CallBudget()
        repeat(60) { assertTrue(b.take(1000)) }
        assertFalse(b.take(5000))
        assertTrue(b.take(11_000))
    }

    @Test
    fun quoteTrimsAndKeepsContext() {
        val text = "The quick brown fox jumps over the lazy dog"
        val q = quoteOf(text, 9, 20)!!
        assertEquals("brown fox", q.quote)
        assertEquals("The quick ", q.prefix)
        assertEquals(" jumps over the lazy dog", q.suffix)
        assertNull(quoteOf(text, 3, 5))
        assertEquals("brown fox", quoteOf(text, 20, 9)!!.quote)
    }
}

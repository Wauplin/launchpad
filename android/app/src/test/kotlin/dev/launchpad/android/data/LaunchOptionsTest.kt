package dev.launchpad.android.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Calendar

class LaunchOptionsTest {
    @Test
    fun layersMostSpecificWins() {
        val layers: List<ToolLayer> = listOf(mapOf("gh" to false, "hf" to true), mapOf("gh" to true))
        assertTrue(defaultOn(layers, "gh"))
        assertTrue(defaultOn(layers, "hf"))
        assertTrue(defaultOn(layers, "other"))
        assertFalse(defaultOn(layers, "slack:me", base = false))
    }

    @Test
    fun flipKeepsOnlyOverridesThatDiffer() {
        val layers: List<ToolLayer> = listOf(mapOf("gh" to false))
        // Off by default: a tap turns it on for this launch, a second tap removes the override.
        val on = flipLaunch(layers, emptyList(), emptyList(), "gh")
        assertEquals(emptyList<String>() to listOf("gh"), on)
        assertEquals(emptyList<String>() to emptyList<String>(), flipLaunch(layers, on.first, on.second, "gh"))
        // On by default: a tap turns it off.
        assertEquals(listOf("hf") to emptyList<String>(), flipLaunch(layers, emptyList(), emptyList(), "hf"))
        assertFalse(launchOn(layers, listOf("hf"), emptyList(), "hf"))
    }

    @Test
    fun conditionsAreChecked() {
        val now = 1_000_000_000_000L
        assertNull(conditionError(StartCondition.After(30), now))
        assertNotNull(conditionError(StartCondition.After(0), now))
        assertNotNull(conditionError(StartCondition.At(now - 1), now))
        assertNotNull(conditionError(StartCondition.At(now + 400L * 86_400_000), now))
        assertNotNull(conditionError(StartCondition.Agents(emptyList()), now))
        assertEquals("""{"kind":"agents","session_ids":["a"],"states":["done","failed"]}""", StartCondition.Agents(listOf("a"), listOf("done", "failed")).json().toString())
    }

    @Test
    fun atStartsAtTheNextSevenOClock() {
        val now = Calendar.getInstance().apply { set(2026, 10, 30, 8, 15, 0) }
        val at = newCondition("at", null, now) as StartCondition.At
        val c = Calendar.getInstance().apply { timeInMillis = at.at }
        assertEquals(7, c.get(Calendar.HOUR_OF_DAY))
        assertTrue(at.at > now.timeInMillis && at.at - now.timeInMillis < 24 * 3_600_000L)
        assertNull(newCondition("quota", null, now))
    }

    @Test
    fun cronDraftDefaultsAndErrors() {
        assertEquals("""[{"kind":"previous_run_finished"},{"kind":"quota_left","window":"five_hour","min_left_percent":20}]""", CronDraft.default(true).conditions().toString())
        assertEquals("""[{"kind":"previous_run_finished"}]""", CronDraft.default(false).conditions().toString())
        assertNotNull(CronDraft(quotas = listOf("weekly" to 0)).error(true))
        assertNotNull(CronDraft().error(false))
        assertNull(CronDraft.default(false).error(false))
    }
}

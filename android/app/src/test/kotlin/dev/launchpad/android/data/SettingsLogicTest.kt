package dev.launchpad.android.data

import dev.launchpad.android.gen.Runner
import dev.launchpad.android.gen.RunnerStatus
import org.junit.Assert.assertEquals
import org.junit.Test
import java.util.TimeZone

class SettingsLogicTest {
    private fun runner(state: String = "approved", connected: Boolean = true, compat: String? = "same", refused: String? = null) =
        RunnerStatus(runner = Runner(state = state), connected = connected, compat = compat, refused = refused)

    @Test
    fun runnersRowStateOrder() {
        assertEquals("0 runners" to false, runnersRowState(emptyList()))
        assertEquals("1 runner" to false, runnersRowState(listOf(runner(), runner(state = "pending"))))
        assertEquals("1 offline" to true, runnersRowState(listOf(runner(), runner(connected = false))))
        // Outdated wins over offline, refused over both; an offline outdated runner is only offline.
        assertEquals("1 to update" to true, runnersRowState(listOf(runner(compat = "outdated"), runner(connected = false, compat = "outdated"))))
        assertEquals("1 refused" to true, runnersRowState(listOf(runner(refused = "not Linux", connected = false), runner(compat = "outdated"))))
    }

    @Test
    fun monthBoundsCrossYearAndDst() {
        val paris = TimeZone.getTimeZone("Europe/Paris")
        val (from, until) = monthBounds(2026, 11, paris)
        assertEquals(1796079600000L, from) // 2026-12-01T00:00+01:00
        assertEquals(1798758000000L, until) // 2027-01-01T00:00+01:00
        // March has a DST change: 31 days minus one hour.
        val (a, b) = monthBounds(2026, 2, paris)
        assertEquals(31L * 86_400_000 - 3_600_000, b - a)
        assertEquals(2027 to 0, addMonths(2026, 11, 1))
        assertEquals(2025 to 11, addMonths(2026, 0, -1))
    }

    @Test
    fun amounts() {
        assertEquals("<$0.01", usd(0.001))
        assertEquals("$0.00", usd(0.0))
        assertEquals("$1,234.50", usd(1234.5))
        assertEquals("$12.3K", usd(12_300.0))
        assertEquals("950", compact(950.0))
        assertEquals("1.2M", compact(1_200_000.0))
        assertEquals("2K", compact(2000.0))
        assertEquals("main 0123abcd", homeVersionLabel("main", "0123abcd" + "0".repeat(32)))
        assertEquals("v1.2.0", homeVersionLabel("release", "v1.2.0"))
        assertEquals("team-chat-", connectionName("Team Chat!"))
    }
}

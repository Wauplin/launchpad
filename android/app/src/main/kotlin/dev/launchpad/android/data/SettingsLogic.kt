package dev.launchpad.android.data

import dev.launchpad.android.gen.RunnerStatus
import java.util.Calendar
import java.util.Locale

// Pure helpers of the native Settings pages (web/src/features/settings/), kept apart so they can be unit-tested.

/** "1 preset", "3 presets". */
fun plural(n: Int, one: String, many: String = "${one}s") = "$n ${if (n == 1) one else many}"

/**
 * The Settings row of Home and runners (web PhoneSettings): refused, then to update, then offline, else the count of
 * approved runners. The Boolean says the state needs the owner (amber).
 */
fun runnersRowState(list: List<RunnerStatus>): Pair<String, Boolean> {
    val approved = list.filter { it.runner.state == "approved" }
    val refused = approved.count { it.refused != null && it.refused.isNotEmpty() }
    val outdated = approved.count { it.connected && it.compat == "outdated" }
    val offline = approved.count { !it.connected && it.refused.isNullOrEmpty() }
    val text = when {
        refused > 0 -> "$refused refused"
        outdated > 0 -> "$outdated to update"
        offline > 0 -> "$offline offline"
        else -> plural(approved.size, "runner")
    }
    return text to (refused + outdated + offline > 0)
}

/** A connected outdated runner whose build updates itself on Home's request (web RunnerUpdate `canSelfUpdate`). */
fun canSelfUpdate(r: RunnerStatus): Boolean = r.connected && r.compat == "outdated" && r.runner.capabilities.self_update

/** The local-time bounds of a month, in ms: the first instant of `month` and of the next one (web AgentActivity). */
fun monthBounds(year: Int, month: Int, zone: java.util.TimeZone = java.util.TimeZone.getDefault()): Pair<Long, Long> {
    val c = Calendar.getInstance(zone).apply { clear(); set(year, month, 1, 0, 0, 0) }
    val from = c.timeInMillis
    c.add(Calendar.MONTH, 1)
    return from to c.timeInMillis
}

/** Moves (year, month 0-11) by `delta` months. */
fun addMonths(year: Int, month: Int, delta: Int): Pair<Int, Int> {
    val total = year * 12 + month + delta
    return Math.floorDiv(total, 12) to Math.floorMod(total, 12)
}

/** The web's `usd`: cents below $10,000, compact above, "<$0.01" for a cost too small to show. */
fun usd(value: Double): String = when {
    value > 0 && value < 0.005 -> "<$0.01"
    value >= 10_000 -> "$" + compact(value)
    else -> "$" + String.format(Locale.US, "%,.2f", value)
}

/** The web's compact numbers: 950, 1.2K, 3.4M, 1.1B. */
fun compact(value: Double): String {
    fun one(v: Double, unit: String): String {
        val s = String.format(Locale.US, "%.1f", v)
        return (if (s.endsWith(".0")) s.dropLast(2) else s) + unit
    }
    return when {
        value >= 1e9 -> one(value / 1e9, "B")
        value >= 1e6 -> one(value / 1e6, "M")
        value >= 1e3 -> one(value / 1e3, "K")
        else -> one(value, "")
    }
}

/** A Home version as the web shows it: a main commit cut to 8 characters, prefixed with "main". */
fun homeVersionLabel(channel: String?, v: String): String {
    val short = if (Regex("^[0-9a-f]{40}$").matches(v)) v.take(8) else v
    return if (channel == "main") "main $short" else v
}

/** A connection name as agents use it: lower case, letters, digits and dashes (web ConnectionsView). */
fun connectionName(text: String): String = text.lowercase().replace(Regex("[^a-z0-9-]"), "-")

package dev.launchpad.android.data

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

// Pure parts of the launch composer's options (web/src/features/launch/DelaySelector.tsx, CronSelector.tsx and
// web/src/lib/toolDefaults.ts): start conditions, routine drafts and the tool layers. Kept free of Android so they are
// unit tested (LaunchOptionsTest).

/** A start condition of a scheduled launch (`LaunchDelay` in Rust). */
sealed interface StartCondition {
    data class After(val minutes: Int) : StartCondition
    data class At(val at: Long) : StartCondition
    data class Agents(val ids: List<String>, val states: List<String> = emptyList()) : StartCondition
    data class Quota(val harness: String, val window: String = "five_hour") : StartCondition

    fun json(): JsonObject = when (this) {
        is After -> buildJsonObject { put("kind", "in"); put("minutes", minutes) }
        is At -> buildJsonObject { put("kind", "at"); put("at", at) }
        is Agents -> buildJsonObject {
            put("kind", "agents")
            put("session_ids", JsonArray(ids.map { JsonPrimitive(it) }))
            if (states.isNotEmpty()) put("states", JsonArray(states.map { JsonPrimitive(it) }))
        }
        is Quota -> buildJsonObject { put("kind", "quota"); put("harness", harness); put("window", window) }
    }
}

/** The states an `agents` condition can wait for (`AgentState`); none means Done. */
val AGENT_STATES = listOf(
    "done" to "Done", "asking" to "asking a question", "failed" to "failed or interrupted", "stopped" to "stopped",
    "quota_paused" to "quota paused", "sleeping" to "sleeping", "archived" to "archived", "working" to "working",
)

/** The kinds of the Add a start condition menu, with the web's labels. */
val CONDITION_KINDS = listOf("in" to "After a delay", "at" to "At a date and time", "agents" to "After agents are Done (or another state)", "quota" to "When a quota resets")

/** The first problem of one condition (`conditionError`), or null. */
fun conditionError(c: StartCondition, now: Long = System.currentTimeMillis()): String? = when (c) {
    is StartCondition.After -> if (c.minutes < 1 || c.minutes > 525_600) "Enter a delay from 1 minute to 1 year." else null
    is StartCondition.At -> if (c.at <= now || c.at > now + 366L * 86_400_000) "Choose a future date within the next year." else null
    is StartCondition.Agents -> if (c.ids.isEmpty()) "Select the agents to wait for." else null
    is StartCondition.Quota -> null
}

fun conditionsError(conditions: List<StartCondition>, now: Long = System.currentTimeMillis()): String? = conditions.firstNotNullOfOrNull { conditionError(it, now) }

/** A new condition of a kind: 30 minutes, the next 7:00, no agents yet, the 5-hour reset (`newCondition`). */
fun newCondition(kind: String, harness: String?, now: java.util.Calendar = java.util.Calendar.getInstance()): StartCondition? = when (kind) {
    "in" -> StartCondition.After(30)
    "at" -> {
        val d = now.clone() as java.util.Calendar
        d.set(java.util.Calendar.HOUR_OF_DAY, 7); d.set(java.util.Calendar.MINUTE, 0); d.set(java.util.Calendar.SECOND, 0); d.set(java.util.Calendar.MILLISECOND, 0)
        if (d.timeInMillis <= now.timeInMillis) d.add(java.util.Calendar.DAY_OF_MONTH, 1)
        StartCondition.At(d.timeInMillis)
    }
    "agents" -> StartCondition.Agents(emptyList())
    "quota" -> harness?.let { StartCondition.Quota(it) }
    else -> null
}

/** A routine draft (`CronDraft`): a 5-field schedule, its Run only if conditions and Archive when done. */
data class CronDraft(
    val schedule: String = "0 9 * * 1-5",
    val previousRun: Boolean = true,
    /** Quota conditions: window (`five_hour`, `weekly`) to the minimum share left in percent. */
    val quotas: List<Pair<String, Int>> = listOf("five_hour" to 20),
    val autoArchive: Boolean = false,
) {
    fun conditions(): JsonArray = JsonArray(
        (if (previousRun) listOf(buildJsonObject { put("kind", "previous_run_finished") }) else emptyList()) +
            quotas.map { (w, p) -> buildJsonObject { put("kind", "quota_left"); put("window", w); put("min_left_percent", p) } },
    )

    fun error(supportsQuota: Boolean): String? = when {
        schedule.isBlank() -> "Enter a schedule."
        quotas.any { it.second !in 1..100 } -> "Enter a quota share from 1% to 100%."
        quotas.isNotEmpty() && !supportsQuota -> "This harness has no monitored quota. Remove the quota conditions to enable this routine."
        else -> null
    }

    companion object {
        /** The default routine: weekdays at 9:00, after the previous run, with 20% of the 5-hour quota left when the harness has a quota. */
        fun default(supportsQuota: Boolean) = CronDraft(quotas = if (supportsQuota) listOf("five_hour" to 20) else emptyList())
    }
}

val CRON_PRESETS = listOf("Every hour" to "0 * * * *", "Every day at 9:00" to "0 9 * * *", "Weekdays at 9:00" to "0 9 * * 1-5", "Mondays at 9:00" to "0 9 * * 1")

// ------------------------------------------------------------------------------------------- tools (toolDefaults.ts)

typealias ToolLayer = Map<String, Boolean>?

/** Slack profiles act in someone's name: only the owner switches one on. */
fun optIn(key: String) = key.startsWith("slack:")

/** The default of `key` under these layers (most general first); `base` when no layer names it. */
fun defaultOn(layers: List<ToolLayer>, key: String, base: Boolean = true): Boolean {
    for (layer in layers.asReversed()) layer?.get(key)?.let { return it }
    return base
}

/** Whether `key` is on for a launch: its own choice, else the defaults. */
fun launchOn(layers: List<ToolLayer>, off: List<String>, on: List<String>, key: String, base: Boolean = true): Boolean = when (key) {
    in on -> true
    in off -> false
    else -> defaultOn(layers, key, base)
}

/** The launch choice after a tap on `key`: an override only when it differs from the default. */
fun flipLaunch(layers: List<ToolLayer>, off: List<String>, on: List<String>, key: String, itemBase: Boolean = true): Pair<List<String>, List<String>> {
    val now = launchOn(layers, off, on, key, itemBase)
    val base = defaultOn(layers, key, itemBase)
    val newOff = off - key
    val newOn = on - key
    if (!now == base) return newOff to newOn
    return if (now) (newOff + key) to newOn else newOff to (newOn + key)
}

package dev.launchpad.android.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.launchpad.android.data.addMonths
import dev.launchpad.android.data.compact
import dev.launchpad.android.data.monthBounds
import dev.launchpad.android.data.usd
import dev.launchpad.android.gen.AgentRun
import kotlinx.serialization.builtins.ListSerializer
import java.util.Calendar
import java.util.Locale

// Settings → Usage (web/src/features/settings/AnalyticsView.tsx, AgentActivity.tsx): agents, tokens or estimated
// cost per month, read-only: the month's totals, a bar per day and the total per harness × profile.

/** What a run adds to a metric; null leaves it out (web lib/usage.ts `runAmount`). */
private fun amount(run: AgentRun, metric: String): Double? = when (metric) {
    "agents" -> 1.0
    "tokens" -> run.input_tokens + run.cached_tokens + run.output_tokens
    else -> run.cost_usd?.takeIf { it > 0 && it.isFinite() }
}

@Composable
fun UsageScreen() {
    val c = LocalLp.current
    val now = Calendar.getInstance()
    var year by rememberSaveable { mutableStateOf(now.get(Calendar.YEAR)) }
    var month by rememberSaveable { mutableStateOf(now.get(Calendar.MONTH)) }
    var metric by rememberSaveable { mutableStateOf("agents") }
    val (from, until) = monthBounds(year, month)
    val runs = rememberRead("usage-$from", "/api/analytics/runs?from=$from&until=$until", ListSerializer(AgentRun.serializer()))
    val harnesses = rememberHarnesses()
    val profiles = rememberConfigProfiles().value?.config?.profiles.orEmpty()
    val label = java.text.SimpleDateFormat("MMMM yyyy", Locale.getDefault()).format(java.util.Date(from))
    fun format(v: Double) = when (metric) { "tokens" -> compact(v); "cost" -> usd(v); else -> v.toLong().toString() }
    Page("Usage", actions = { BrowserGlyph("/settings/usage") }) {
        item {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Muted("Session starts, token usage and estimated cost, split by harness and profile.")
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(label, Modifier.weight(1f), fontSize = Type.title, fontWeight = FontWeight.SemiBold, color = c.tealInk)
                    SmallButton(null, "←") { addMonths(year, month, -1).let { year = it.first; month = it.second } }
                    SmallButton(null, "Today") { val t = Calendar.getInstance(); year = t.get(Calendar.YEAR); month = t.get(Calendar.MONTH) }
                    SmallButton(null, "→") { addMonths(year, month, 1).let { year = it.first; month = it.second } }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    for ((id, name) in listOf("agents" to "Agents", "tokens" to "Tokens", "cost" to "Cost")) FilterChip(selected = metric == id, onClick = { metric = id }, label = { Text(name, fontSize = Type.small) })
                }
            }
        }
        item { ReadState(runs, "agent activity") }
        val list = runs.value ?: return@Page
        val days = Calendar.getInstance().apply { timeInMillis = from }.getActualMaximum(Calendar.DAY_OF_MONTH)
        val perDay = DoubleArray(days)
        val groups = LinkedHashMap<Pair<String, String?>, Double>()
        var counted = 0
        for (r in list) {
            val a = amount(r, metric) ?: continue
            counted++
            val d = Calendar.getInstance().apply { timeInMillis = r.started_at.toLong() }.get(Calendar.DAY_OF_MONTH) - 1
            if (d in 0 until days) perDay[d] += a
            val k = r.harness to r.profile
            groups[k] = (groups[k] ?: 0.0) + a
        }
        val total = groups.values.sum()
        val peak = perDay.maxOrNull() ?: 0.0
        val stats: List<Pair<String, String>> = when (metric) {
            "tokens" -> listOf(
                compact(total) to "total tokens", compact(list.sumOf { it.input_tokens }) to "input tokens",
                compact(list.sumOf { it.cached_tokens }) to "cached input", compact(list.sumOf { it.output_tokens }) to "output tokens",
            )
            "cost" -> listOf(usd(total) to "estimated cost (USD)", counted.toString() to "sessions with a cost", usd(if (counted > 0) total / counted else 0.0) to "average per session", usd(peak) to "highest day")
            else -> listOf(list.size.toString() to "agents started", perDay.count { it > 0 }.toString() to "active days", format(peak) to "busiest day")
        }
        item {
            Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp).clip(RoundedCornerShape(10.dp)).background(c.chrome).padding(10.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for ((v, l) in stats) Column(Modifier.weight(1f)) {
                    Text(v, fontSize = Type.title, fontWeight = FontWeight.SemiBold, color = c.ink, maxLines = 1)
                    Text(l, fontSize = Type.tiny, color = c.ink3, maxLines = 2)
                }
            }
        }
        item {
            val unit = when (metric) { "tokens" -> "tokens"; "cost" -> "estimated cost"; else -> "agents" }
            val busiest = perDay.indices.maxByOrNull { perDay[it] }
            Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Row { Text(if (metric == "agents") "DAILY STARTS" else if (metric == "tokens") "TOKENS BY SESSION START DATE" else "ESTIMATED USD COST BY START DATE", Modifier.weight(1f), fontSize = Type.tiny, color = c.ink3); Text("Peak · ${format(peak)}", fontSize = Type.tiny, color = c.ink3) }
                val bar = c.teal
                val base = c.line
                Canvas(Modifier.fillMaxWidth().height(120.dp).semantics { contentDescription = "Daily $unit of $label" + (busiest?.takeIf { peak > 0 }?.let { ", busiest day ${it + 1}: ${format(peak)}" } ?: "") }) {
                    val w = size.width / days
                    for (i in 0 until days) {
                        val h = if (peak > 0) (perDay[i] / peak * size.height).toFloat() else 0f
                        if (h > 0) drawRect(bar, Offset(i * w + w * 0.15f, size.height - h), Size(w * 0.7f, h))
                        else drawRect(base, Offset(i * w + w * 0.15f, size.height - 1f), Size(w * 0.7f, 1f))
                    }
                }
                Row(Modifier.fillMaxWidth()) {
                    for (i in 0 until days) Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
                        if (i == 0 || (i + 1) % 5 == 0) Text("${i + 1}", fontSize = Type.tiny, color = c.ink3, maxLines = 1)
                    }
                }
            }
        }
        if (total == 0.0) item {
            Muted(
                when (metric) {
                    "tokens" -> "No reported tokens for sessions started this month."
                    "cost" -> "No cost estimate is available for sessions started this month."
                    else -> "No agents started this month. Activity will appear here after a launch."
                },
                Modifier.padding(16.dp),
            )
        } else {
            item { SectionTitle("By harness and profile") }
            val sorted = groups.entries.sortedWith(compareByDescending<Map.Entry<Pair<String, String?>, Double>> { it.value }.thenBy { it.key.toString() })
            items(sorted.size) { i ->
                val (k, v) = sorted[i].key to sorted[i].value
                val harness = harnesses.firstOrNull { it.id == k.first }?.name ?: k.first
                val profile = profiles.firstOrNull { it.harness == k.first && it.id == k.second }?.name ?: k.second ?: "Default"
                Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                    Row {
                        Text("$harness · $profile", Modifier.weight(1f), fontSize = Type.body, color = c.ink, maxLines = 1)
                        Text(format(v), fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink)
                    }
                    Box(Modifier.fillMaxWidth().height(6.dp).clip(RoundedCornerShape(3.dp)).background(c.sunk)) {
                        Box(Modifier.fillMaxWidth((v / total).toFloat().coerceIn(0f, 1f)).fillMaxHeight().background(c.teal))
                    }
                }
            }
        }
        item {
            val uncosted = list.size - counted
            val codexRuns = list.filter { it.harness == "codex" }
            val codexCosts = codexRuns.mapNotNull { it.cost_usd }
            val incomplete = codexRuns.count { it.api_estimate_incomplete }
            if (codexRuns.isNotEmpty()) {
                val amount = if (codexCosts.isEmpty()) "Unavailable" else usd(codexCosts.sum())
                val coverage = if (incomplete > 0) " · Incomplete for $incomplete of ${codexRuns.size} Codex sessions" else ""
                Muted("Codex API equivalent · $amount$coverage", Modifier.padding(horizontal = 16.dp))
            }
            Muted(
                when (metric) {
                    "tokens" -> "Session token totals (input + cached input + output) are grouped by start date, including later follow-ups. "
                    "cost" -> "USD estimates use reported costs and Codex’s recoverable token usage at current Standard API rates. Estimates are grouped by session start date, including later follow-ups. Subscription charges are billed separately. Missing usage, model attribution or rates can leave a partial Codex estimate. Sessions without a cost are excluded" + (if (uncosted > 0) " · $uncosted this month. " else ". ")
                    else -> "One count per saved session on its start date, including archived sessions. "
                } + "Every workspace · your timezone (${java.util.TimeZone.getDefault().id}).",
                Modifier.padding(16.dp),
            )
        }
    }
}

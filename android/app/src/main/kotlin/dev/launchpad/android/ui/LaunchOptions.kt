package dev.launchpad.android.ui

import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import dev.launchpad.android.Graph
import dev.launchpad.android.data.AGENT_STATES
import dev.launchpad.android.data.CONDITION_KINDS
import dev.launchpad.android.data.CRON_PRESETS
import dev.launchpad.android.data.CronDraft
import dev.launchpad.android.data.StartCondition
import dev.launchpad.android.data.ToolLayer
import dev.launchpad.android.data.conditionError
import dev.launchpad.android.data.defaultOn
import dev.launchpad.android.data.flipLaunch
import dev.launchpad.android.data.launchOn
import dev.launchpad.android.data.titleOf
import dev.launchpad.android.gen.BurstOverview
import dev.launchpad.android.gen.HarnessDescriptor
import dev.launchpad.android.gen.McpServer
import dev.launchpad.android.gen.RunnerStatus
import dev.launchpad.android.gen.ScheduledLaunch
import dev.launchpad.android.gen.Session
import dev.launchpad.android.gen.SlackProfile
import dev.launchpad.android.gen.Tool
import dev.launchpad.android.gen.ToolDefaults
import dev.launchpad.android.gen.VaultOverview
import dev.launchpad.android.net.HomeException
import kotlinx.coroutines.delay
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.serializer
import java.net.URLEncoder
import java.text.DateFormat
import java.util.Calendar
import java.util.TimeZone

// The launch composer's options that the phone website has in its Launch options sheet and the Launch ▾ menu
// (web/src/features/launch/Composer.tsx, DelaySelector.tsx, CronSelector.tsx, LaunchExtras.tsx): Run in (a new
// worktree from a branch), Into, Runner, Tools, Start later and Repeat on a schedule.

private fun enc(s: String) = URLEncoder.encode(s, "UTF-8").replace("+", "%20")

/** `GET /api/projects/<id>/branches`. */
@Serializable
data class Branches(val current: String? = null, val branches: List<String> = emptyList())

/** A read that never fails the screen: null while loading or when Home refuses it. */
@Composable
fun <T> quietRead(key: Any?, path: String?, read: suspend (String) -> T): T? {
    var value by remember(key) { mutableStateOf<T?>(null) }
    LaunchedEffect(key, path) { if (path != null) value = try { read(path) } catch (_: HomeException) { null } }
    return value
}

@Composable
fun rememberBranches(projectId: String?): Branches? = quietRead(projectId, projectId?.let { "/api/projects/${enc(it)}/branches" }) { Graph.home.get(it, Branches.serializer()) }

@Composable
fun rememberHarnesses(): List<HarnessDescriptor> = quietRead("harnesses", "/api/harnesses") { Graph.home.get(it, ListSerializer(HarnessDescriptor.serializer())) } ?: emptyList()

/** Run in: a new worktree from the default branch or another branch (the web's RunIn, its first section). */
@Composable
fun RunInChoice(branches: Branches?, base: String?, onBase: (String?) -> Unit) {
    val options = listOf<Pair<String?, String>>(null to ("Default branch" + (branches?.current?.let { " ($it)" } ?: ""))) +
        (branches?.branches ?: emptyList()).filter { it != branches?.current }.map { it to it }
    Choice("Run in", "New worktree from " + (base ?: ("default branch" + (branches?.current?.let { " ($it)" } ?: ""))), options) { onBase(it) }
    Muted("A fresh clone from Home Git, on a new branch.")
}

/** Into: where the merge, Local PR or pull request goes; by default the branch it starts from. */
@Composable
fun IntoChoice(branches: Branches?, base: String?, into: String?, onInto: (String?) -> Unit) {
    val same = base ?: branches?.current ?: "main"
    val options = listOf<Pair<String?, String>>(null to "Same as From ($same)") + ((branches?.branches ?: emptyList()).filter { !it.startsWith("lp/") } + listOfNotNull(into)).distinct().map { it to it }
    Choice("Into", into ?: "Same as From ($same)", options) { onInto(it) }
}

/** Runner: Automatic, an approved runner (offline or outdated ones cannot be chosen) or Burst (LaunchExtras `RunnerChoice`). */
@Composable
fun RunnerChoice(runnerId: String?, onRunner: (String?) -> Unit) {
    val runners = quietRead("runners", "/api/runners") { Graph.home.get(it, ListSerializer(RunnerStatus.serializer())) }?.filter { it.runner.state == "approved" } ?: emptyList()
    val burst = quietRead("burst", "/api/burst") { Graph.home.get(it, BurstOverview.serializer()) }
    fun label(r: RunnerStatus) = r.runner.name + (if (r.runner.capabilities.vm) " · Local VM" else "") + (if (r.runner.capabilities.docker) " · Docker" else "") +
        (if (!r.connected) " · offline" else if (r.compat == "outdated") " · needs an update" else "")
    val usable = runners.filter { it.connected && it.compat != "outdated" }
    val options = listOf<Pair<String?, String>>(null to "Automatic") + usable.map { it.runner.id to label(it) } + (if (burst != null && burst.unavailable == null) listOf<Pair<String?, String>>("burst" to "Burst · HF Job") else emptyList())
    val name = when (runnerId) { null -> "Automatic"; "burst" -> "Burst · HF Job"; else -> runners.firstOrNull { it.runner.id == runnerId }?.let(::label) ?: "a runner" }
    Choice("Runner", name, options) { onRunner(it) }
    val online = runners.any { it.connected && it.compat == "same" && it.guard?.paused != true }
    Muted(
        when {
            runnerId == "burst" -> "An HF Job started by Home for this session: no laptop needed. It stops after each turn, once Home has saved everything; the next message starts a new one."
            runnerId == null && burst?.unavailable != null -> "The first runner that takes launches. ${burst.unavailable}."
            runnerId == null && online -> "The first runner that takes launches, else Burst (an HF Job started by Home)."
            runnerId == null -> "No runner takes launches now: this one starts on Burst, an HF Job started by Home."
            else -> "A task that needs Docker runs on a Local VM runner: Docker needs root, so it never runs in a jail."
        },
    )
    val unavailable = runners.filter { !it.connected || it.compat == "outdated" }
    if (unavailable.isNotEmpty()) Muted("Not available now: " + unavailable.joinToString { label(it) })
}

/** A tool of a launch (LaunchExtras `useLaunchTools`): a registry tool, an MCP server (`mcp:<id>`) or a Slack profile (`slack:<handle>`). */
data class LaunchTool(val key: String, val name: String, val base: Boolean, val tool: Tool? = null)

private fun hostConflict(kept: List<Tool>, t: Tool): Tool? {
    val credential = t.credential ?: return null
    return kept.firstOrNull { k -> k.credential != null && k.credential != credential && k.hosts.any { a -> t.hosts.any { b -> a.host.equals(b.host, ignoreCase = true) } } }
}

/**
 * Tools: the tools and MCP servers granted in the launch's workspace and the Slack profiles, on by their defaults
 * (workspace, then folder), and switched on or off for this launch (`tools_off`, `tools_on`). Two tools that send
 * different tokens to one host exclude each other: the first that is on wins.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ToolsChoice(workspaceId: String, folderId: String?, off: List<String>, on: List<String>, onChange: (List<String>, List<String>) -> Unit) {
    val vault = quietRead("vault", "/api/vault") { Graph.home.get(it, VaultOverview.serializer()) }
    val mcp = quietRead("mcp", "/api/mcp") { Graph.home.get(it, ListSerializer(McpServer.serializer())) } ?: emptyList()
    val slack = quietRead("slack-profiles", "/api/slack/profiles") { Graph.home.get(it, ListSerializer(SlackProfile.serializer())) } ?: emptyList()
    val defaults = quietRead("tool-defaults", "/api/tool-defaults") { Graph.home.get(it, ToolDefaults.serializer()) }
    val granted = (vault?.tools ?: emptyList()).filter { "*" in it.workspaces || workspaceId in it.workspaces }
    val servers = mcp.filter { "*" in it.workspaces || workspaceId in it.workspaces }
    val items = granted.map { LaunchTool(it.id, it.name, true, it) } + servers.map { LaunchTool("mcp:${it.id}", "${it.name} · MCP", true) } + slack.map { LaunchTool("slack:${it.handle}", "Slack · ${it.name}", it.default_on) }
    if (items.isEmpty()) return
    val layers: List<ToolLayer> = listOf(defaults?.workspaces?.get(workspaceId), folderId?.let { defaults?.folders?.get(it) })
    val kept = mutableListOf<Tool>().apply { for (t in granted) if (launchOn(layers, off, on, t.id) && hostConflict(this, t) == null) add(t) }
    fun isOn(i: LaunchTool) = if (i.tool != null) kept.any { it.id == i.key } else launchOn(layers, off, on, i.key, i.base)
    fun flip(i: LaunchTool) {
        val t = i.tool
        if (t != null && kept.any { it.id == i.key }) {
            if (launchOn(layers, off, on, i.key)) flipLaunch(layers, off, on, i.key).let { onChange(it.first, it.second) }
            return
        }
        var next = if (launchOn(layers, off, on, i.key, i.base)) off to on else flipLaunch(layers, off, on, i.key, i.base)
        if (t == null && launchOn(layers, off, on, i.key, i.base)) next = flipLaunch(layers, off, on, i.key, i.base)
        if (t != null) for (r in granted.filter { x -> x.id != t.id && (hostConflict(listOf(x), t) != null || hostConflict(listOf(t), x) != null) }) {
            if (launchOn(layers, next.first, next.second, r.id)) next = flipLaunch(layers, next.first, next.second, r.id)
        }
        onChange(next.first, next.second)
    }
    val c = LocalLp.current
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text("Tools", fontSize = Type.small, color = c.ink3)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            for (i in items) FilterChip(selected = isOn(i), onClick = { flip(i) }, label = { Text(i.name, fontSize = Type.small) })
        }
        Muted((if (items.any { isOn(it) != defaultOn(layers, it.key, it.base) }) "Changed for this launch. " else "") + "Defaults come from the workspace and the folder.")
    }
}

// ---------------------------------------------------------------------------------------------------- Start later

private val dateTime: DateFormat get() = DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT)

/** Start later: the conditions, all of which must hold (DelaySelector). */
@Composable
fun StartConditions(conditions: List<StartCondition>, harness: String?, sessions: List<Session>, onChange: (List<StartCondition>) -> Unit) {
    val harnesses = rememberHarnesses()
    val quotaHarnesses = harnesses.filter { it.capabilities.quota && it.id != null }
    val quotaHarness = quotaHarnesses.firstOrNull { it.id == harness }?.id ?: quotaHarnesses.firstOrNull()?.id
    val schedules = quietRead("schedules", "/api/launch/schedules") { Graph.home.get(it, ListSerializer(ScheduledLaunch.serializer())) } ?: emptyList()
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Muted(if (conditions.isEmpty()) "Add a condition to schedule it." else if (conditions.size == 1) "When this condition is met." else "When all of these conditions are met.")
        conditions.forEachIndexed { i, cond ->
            ConditionEditor(cond, quotaHarnesses, sessions, schedules, onChange = { next -> onChange(conditions.mapIndexed { j, x -> if (j == i) next else x }) }, onRemove = { onChange(conditions.filterIndexed { j, _ -> j != i }) })
        }
        val hasAgents = conditions.any { it is StartCondition.Agents }
        val kinds = CONDITION_KINDS.filter { (k, _) -> !(k == "agents" && hasAgents) && !(k == "quota" && quotaHarness == null) }
        Choice(if (conditions.isEmpty()) "Start" else "Add another condition", "Add a start condition…", kinds.map { it.first to it.second + "…" }) { kind ->
            dev.launchpad.android.data.newCondition(kind, if (kind == "quota") quotaHarness else harness)?.let { onChange(conditions + it) }
        }
        if (conditions.isNotEmpty()) Muted("Launchpad starts it automatically while Home runs, including after a restart.")
    }
}

@OptIn(ExperimentalLayoutApi::class, ExperimentalMaterial3Api::class)
@Composable
private fun ConditionEditor(cond: StartCondition, quotaHarnesses: List<HarnessDescriptor>, sessions: List<Session>, schedules: List<ScheduledLaunch>, onChange: (StartCondition) -> Unit, onRemove: () -> Unit) {
    val c = LocalLp.current
    Column(
        Modifier.fillMaxWidth().border(1.dp, c.line, RoundedCornerShape(10.dp)).padding(10.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            val kind = when (cond) { is StartCondition.After -> "in"; is StartCondition.At -> "at"; is StartCondition.Agents -> "agents"; is StartCondition.Quota -> "quota" }
            Text(CONDITION_KINDS.first { it.first == kind }.second, Modifier.weight(1f), fontSize = Type.small, fontWeight = FontWeight.SemiBold, color = c.ink2)
            TextButton(onClick = onRemove) { Text("Remove", fontSize = Type.small) }
        }
        when (cond) {
            is StartCondition.After -> {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    for (m in listOf(15, 30, 60)) FilterChip(selected = cond.minutes == m, onClick = { onChange(StartCondition.After(m)) }, label = { Text(if (m == 60) "1 hour" else "$m min", fontSize = Type.small) })
                }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(
                        if (cond.minutes > 0) cond.minutes.toString() else "", { onChange(StartCondition.After(it.filter(Char::isDigit).take(6).toIntOrNull() ?: 0)) },
                        Modifier.width(110.dp), singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number), label = { Text("Minutes") },
                    )
                    Muted("after you tap Schedule")
                }
            }
            is StartCondition.At -> {
                var pickDate by remember { mutableStateOf(false) }
                var pickTime by remember { mutableStateOf(false) }
                val cal = Calendar.getInstance().apply { timeInMillis = cond.at }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    SmallButton("clock", DateFormat.getDateInstance(DateFormat.MEDIUM).format(cal.time)) { pickDate = true }
                    SmallButton(null, DateFormat.getTimeInstance(DateFormat.SHORT).format(cal.time)) { pickTime = true }
                }
                Muted("Your local time · ${TimeZone.getDefault().id}")
                if (pickDate) {
                    // The date picker works in UTC days: keep the local hour and minute.
                    val utc = Calendar.getInstance(TimeZone.getTimeZone("UTC")).apply { clear(); set(cal.get(Calendar.YEAR), cal.get(Calendar.MONTH), cal.get(Calendar.DAY_OF_MONTH)) }
                    val state = rememberDatePickerState(initialSelectedDateMillis = utc.timeInMillis)
                    DatePickerDialog(
                        onDismissRequest = { pickDate = false },
                        confirmButton = {
                            TextButton(onClick = {
                                pickDate = false
                                state.selectedDateMillis?.let { ms ->
                                    val d = Calendar.getInstance(TimeZone.getTimeZone("UTC")).apply { timeInMillis = ms }
                                    val next = (cal.clone() as Calendar).apply { set(d.get(Calendar.YEAR), d.get(Calendar.MONTH), d.get(Calendar.DAY_OF_MONTH)) }
                                    onChange(StartCondition.At(next.timeInMillis))
                                }
                            }) { Text("OK") }
                        },
                        dismissButton = { TextButton(onClick = { pickDate = false }) { Text("Cancel") } },
                    ) { DatePicker(state) }
                }
                if (pickTime) {
                    val state = rememberTimePickerState(cal.get(Calendar.HOUR_OF_DAY), cal.get(Calendar.MINUTE))
                    Dialog(onDismissRequest = { pickTime = false }) {
                        androidx.compose.material3.Surface(shape = RoundedCornerShape(16.dp), color = c.paper) {
                            Column(Modifier.padding(16.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                                TimePicker(state)
                                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                                    TextButton(onClick = { pickTime = false }) { Text("Cancel") }
                                    TextButton(onClick = {
                                        pickTime = false
                                        val next = (cal.clone() as Calendar).apply { set(Calendar.HOUR_OF_DAY, state.hour); set(Calendar.MINUTE, state.minute); set(Calendar.SECOND, 0); set(Calendar.MILLISECOND, 0) }
                                        onChange(StartCondition.At(next.timeInMillis))
                                    }) { Text("OK") }
                                }
                            }
                        }
                    }
                }
            }
            is StartCondition.Agents -> {
                AgentPicker(cond.ids, sessions, schedules) { onChange(cond.copy(ids = it)) }
                Text("Each agent is in one of these states", fontSize = Type.small, color = c.ink2)
                val chosen = cond.states.ifEmpty { listOf("done") }
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    for ((state, label) in AGENT_STATES) FilterChip(selected = state in chosen, onClick = {
                        val next = if (state in chosen) chosen - state else chosen + state
                        onChange(cond.copy(states = if (next == listOf("done")) emptyList() else next))
                    }, label = { Text(label, fontSize = Type.small) })
                }
            }
            is StartCondition.Quota -> {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Column(Modifier.weight(1f)) { Choice("Provider", quotaHarnesses.firstOrNull { it.id == cond.harness }?.name ?: cond.harness, quotaHarnesses.map { it.id!! to it.name }) { onChange(cond.copy(harness = it)) } }
                    Column(Modifier.weight(1f)) { Choice("Window", if (cond.window == "weekly") "Weekly quota" else "5-hour quota", listOf("five_hour" to "5-hour quota", "weekly" to "Weekly quota")) { onChange(cond.copy(window = it)) } }
                }
                Muted("Home saves the reset time of a fresh quota reading when you schedule.")
            }
        }
        conditionError(cond)?.let { Text(it, fontSize = Type.small, color = c.danger) }
    }
}

/** The agents to wait for: this workspace's sessions that are not archived (or already chosen), and scheduled agents. */
@Composable
private fun AgentPicker(ids: List<String>, sessions: List<Session>, schedules: List<ScheduledLaunch>, onChange: (List<String>) -> Unit) {
    val c = LocalLp.current
    var filter by remember { mutableStateOf("") }
    val sessionIds = sessions.map { it.id }.toSet()
    val all = schedules.filter { it.resume_session_id == null && it.id !in sessionIds }.map { Triple(it.id, it.title, if (it.status == "queued") "Scheduled" else if (it.status == "failed") "Needs attention" else "Starting") } +
        sessions.filter { it.status != "closed" || it.id in ids }.sortedByDescending { it.started_at }.map { Triple(it.id, titleOf(it), statusOf(it)) }
    val shown = all.filter { it.second.contains(filter, ignoreCase = true) }
    OutlinedTextField(filter, { filter = it }, Modifier.fillMaxWidth(), placeholder = { Text("Find an agent…") }, singleLine = true)
    LazyColumn(Modifier.fillMaxWidth().heightIn(max = 240.dp).border(1.dp, c.line, RoundedCornerShape(8.dp))) {
        items(shown, key = { it.first }) { (id, title, status) ->
            Row(Modifier.fillMaxWidth().heightIn(min = 44.dp).clickable { onChange(if (id in ids) ids - id else ids + id) }.padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                Checkbox(checked = id in ids, onCheckedChange = { onChange(if (id in ids) ids - id else ids + id) })
                Text(title, Modifier.weight(1f), fontSize = Type.small, maxLines = 1)
                Text(status, fontSize = Type.tiny, color = c.ink3, modifier = Modifier.padding(end = 6.dp))
            }
        }
        if (shown.isEmpty()) item { Muted("No matching agents.", Modifier.padding(8.dp)) }
    }
    Muted("${ids.size} selected")
}

private fun statusOf(s: Session): String = dev.launchpad.android.data.statusOf(s).first

// ---------------------------------------------------------------------------------------------------- Repeat

/** Repeat on a schedule: the schedule with its next runs, Run only if and Archive when done (CronSelector). */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun CronEditor(draft: CronDraft, harnessName: String, supportsQuota: Boolean, onChange: (CronDraft) -> Unit, onValid: (Boolean) -> Unit) {
    val c = LocalLp.current
    val zone = TimeZone.getDefault().id
    var next by remember { mutableStateOf<List<Double>?>(null) }
    var nextError by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(draft.schedule) {
        onValid(false)
        delay(300)
        val s = draft.schedule.trim()
        if (s.isEmpty()) { next = null; nextError = null; return@LaunchedEffect }
        try {
            next = Graph.home.get("/api/launch/crons/next?schedule=${enc(s)}&time_zone=${enc(zone)}", ListSerializer(Double.serializer())); nextError = null
        } catch (e: HomeException) { next = null; nextError = e.message }
    }
    val error = draft.error(supportsQuota)
    LaunchedEffect(next, error) { onValid(next != null && error == null) }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            for ((label, s) in CRON_PRESETS) FilterChip(selected = draft.schedule.trim() == s, onClick = { onChange(draft.copy(schedule = s)) }, label = { Text(label, fontSize = Type.small) })
        }
        OutlinedTextField(
            draft.schedule, { onChange(draft.copy(schedule = it)) }, Modifier.fillMaxWidth(), singleLine = true,
            textStyle = androidx.compose.ui.text.TextStyle(fontFamily = FontFamily.Monospace, fontSize = Type.small), placeholder = { Text("minute hour day month weekday") },
        )
        when {
            nextError != null -> Text(nextError!!, fontSize = Type.small, color = c.danger)
            next != null -> Text("Next runs: " + next!!.joinToString(" · ") { dateTime.format(java.util.Date(it.toLong())) }, fontSize = Type.small, color = c.ink2)
        }
        Muted("5 fields: minute, hour, day of month, month, day of week. In your time zone · $zone: the routine keeps it.")
        Text("Run only if", fontSize = Type.small, fontWeight = FontWeight.SemiBold, color = c.ink2)
        Row(Modifier.clickable { onChange(draft.copy(previousRun = !draft.previousRun)) }, verticalAlignment = Alignment.CenterVertically) {
            Checkbox(draft.previousRun, { onChange(draft.copy(previousRun = it)) })
            Text("The previous run is no longer Running", fontSize = Type.small)
        }
        draft.quotas.forEachIndexed { i, (window, percent) ->
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                OutlinedTextField(
                    if (percent > 0) percent.toString() else "", { v -> onChange(draft.copy(quotas = draft.quotas.mapIndexed { j, q -> if (j == i) q.first to (v.filter(Char::isDigit).take(3).toIntOrNull() ?: 0) else q })) },
                    Modifier.width(76.dp), singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number), suffix = { Text("%") },
                )
                Column(Modifier.weight(1f)) {
                    Choice("$harnessName has at least this much left of its", if (window == "weekly") "weekly quota" else "5-hour quota", listOf("five_hour" to "5-hour quota", "weekly" to "weekly quota")) { w ->
                        onChange(draft.copy(quotas = draft.quotas.mapIndexed { j, q -> if (j == i) w to q.second else q }))
                    }
                }
                TextButton(onClick = { onChange(draft.copy(quotas = draft.quotas.filterIndexed { j, _ -> j != i })) }) { Text("Remove", fontSize = Type.small) }
            }
        }
        if (supportsQuota && draft.quotas.size < 2) SmallButton(null, "Add quota condition") {
            onChange(draft.copy(quotas = draft.quotas + ((if (draft.quotas.any { it.first == "five_hour" }) "weekly" else "five_hour") to 20)))
        }
        error?.let { Text(it, fontSize = Type.small, color = c.danger) }
        Muted("A run whose conditions fail is skipped until the next scheduled time. A quota condition needs a quota reading from the last 15 minutes.")
        Row(Modifier.clickable { onChange(draft.copy(autoArchive = !draft.autoArchive)) }, verticalAlignment = Alignment.CenterVertically) {
            Checkbox(draft.autoArchive, { onChange(draft.copy(autoArchive = it)) })
            Text("Archive each run when it ends Done", fontSize = Type.small)
        }
        Muted("Each run starts a new agent with this prompt and ends with a short report. The routine is listed in Schedules.")
    }
}

/** The JSON of an `/api/launch/crons` body around a spec. */
fun cronBody(spec: kotlinx.serialization.json.JsonObject, draft: CronDraft) = kotlinx.serialization.json.buildJsonObject {
    put("spec", spec)
    put("schedule", kotlinx.serialization.json.JsonPrimitive(draft.schedule.trim()))
    put("conditions", draft.conditions())
    put("auto_archive", kotlinx.serialization.json.JsonPrimitive(draft.autoArchive))
    put("time_zone", kotlinx.serialization.json.JsonPrimitive(TimeZone.getDefault().id))
}

package dev.launchpad.android.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.launchpad.android.Graph
import dev.launchpad.android.data.LpJson
import dev.launchpad.android.data.Outgoing
import dev.launchpad.android.data.SendState
import dev.launchpad.android.data.Sends
import dev.launchpad.android.data.CronDraft
import dev.launchpad.android.data.StartCondition
import dev.launchpad.android.data.agents
import dev.launchpad.android.data.conditionsError
import dev.launchpad.android.gen.FileAttachment
import dev.launchpad.android.gen.Preset
import dev.launchpad.android.gen.Profile
import dev.launchpad.android.net.HomeException
import kotlinx.coroutines.launch
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** The choices of When done for a new worktree (web/src/features/launch/worktreeChoices.ts). */
val WHEN_DONE = listOf("keep" to "Keep the branch", "local_pr" to "Local PR", "merge" to "Merge into its base", "draft_pr" to "Draft PR on GitHub", "open_pr" to "Open PR on GitHub", "read_only" to "Read-only")
/** Launch ▾: now, later (start conditions) or repeatedly (a routine). */
val TIMINGS = listOf("now" to "Launch now", "later" to "Start later…", "repeat" to "Repeat on a schedule…")
val PERMISSIONS = listOf("yolo" to "Full access", "auto" to "Auto", "approvals" to "Ask for approvals")

/** Profiles (`GET /api/config`) and agent presets (`GET /api/settings/shared`), cached for the next start. */
private suspend fun loadChoices(): Pair<List<Profile>, List<Preset>> {
    val profiles = runCatching {
        val json = Graph.home.getJson("/api/config")
        ((json as? JsonObject)?.get("config") as? JsonObject)?.get("profiles")?.let { LpJson.decodeFromJsonElement(ListSerializer(Profile.serializer()), it) }
    }.getOrNull()
    val presets = runCatching {
        (Graph.home.getJson("/api/settings/shared") as? JsonObject)?.get("presets")?.let { LpJson.decodeFromJsonElement(ListSerializer(Preset.serializer()), it) }
    }.getOrNull()
    profiles?.let { Graph.cache.write("profiles", ListSerializer(Profile.serializer()), it) }
    presets?.let { Graph.cache.write("presets", ListSerializer(Preset.serializer()), it) }
    return (profiles ?: Graph.cache.read("profiles", ListSerializer(Profile.serializer())) ?: emptyList()) to
        (presets ?: Graph.cache.read("presets", ListSerializer(Preset.serializer())) ?: emptyList())
}

/**
 * The launch composer (web/src/features/launch/Composer.tsx, the phone's full-screen sheet): the prompt and files,
 * Folder, When done, Profile, Permissions, Model, Effort and presets, then Launch. Its defaults are the workspace's
 * latest agent's; the prompt is a draft kept on this phone until launched. Run in, Into, Runner, Tools, Start later
 * and Repeat follow the web's options sheet and Launch ▾ menu. A launch needs a live connection and is never repeated
 * after an uncertain answer.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun LaunchComposer(route: Route.Composer) {
    val c = LocalLp.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val repo = Graph.repo
    val workspace by repo.workspaceId.collectAsStateWithLifecycle()
    val projects by repo.projects.collectAsStateWithLifecycle()
    val sessions by repo.sessions.collectAsStateWithLifecycle()
    val draftKey = "composer-$workspace"
    var text by rememberSaveable(draftKey) { mutableStateOf(route.text.ifBlank { Graph.cache.readText("draft-$draftKey") ?: "" }) }
    val files = remember { mutableStateListOf<FileAttachment>() }
    var uploading by remember { mutableIntStateOf(0) }
    var profiles by remember { mutableStateOf(Graph.cache.read("profiles", ListSerializer(Profile.serializer())) ?: emptyList()) }
    var presets by remember { mutableStateOf(Graph.cache.read("presets", ListSerializer(Preset.serializer())) ?: emptyList()) }
    LaunchedEffect(Unit) { val (p, s) = loadChoices(); profiles = p; presets = s }
    val last = remember(workspace, sessions, projects) { agents(workspace, sessions, projects).maxByOrNull { it.started_at } }
    val folders = remember(projects, workspace) { projects.filter { it.workspace_id == workspace && !it.is_temp && it.bot == null }.sortedWith(compareByDescending<dev.launchpad.android.gen.Project> { it.pinned }.thenBy { it.name.lowercase() }) }
    var folderId by rememberSaveable { mutableStateOf(route.projectId ?: last?.project_id?.takeIf { id -> folders.any { it.id == id } }) }
    val folder = folders.firstOrNull { it.id == folderId }
    var whenDone by rememberSaveable(folderId) { mutableStateOf(folder?.when_done?.takeIf { w -> WHEN_DONE.any { it.first == w } } ?: "keep") }
    var profileId by rememberSaveable { mutableStateOf(last?.launch_spec?.profile) }
    val profile = profiles.firstOrNull { it.id == profileId } ?: profiles.firstOrNull()
    var permission by rememberSaveable { mutableStateOf(last?.launch_spec?.permission_mode?.takeIf { it.isNotEmpty() } ?: "yolo") }
    var model by rememberSaveable { mutableStateOf("") }
    var effort by rememberSaveable { mutableStateOf("") }
    var chosen by rememberSaveable { mutableStateOf(listOf<String>()) }
    var state by remember { mutableStateOf<Outgoing?>(null) }
    // Launch options of the phone website's sheet: Run in (base), Into, Runner, Tools; and when: now, later, repeat.
    var base by rememberSaveable(folderId) { mutableStateOf<String?>(null) }
    var into by rememberSaveable(folderId) { mutableStateOf<String?>(null) }
    var runnerId by rememberSaveable { mutableStateOf<String?>(null) }
    var toolsOff by remember { mutableStateOf(listOf<String>()) }
    var toolsOn by remember { mutableStateOf(listOf<String>()) }
    var timing by rememberSaveable { mutableStateOf("now") }
    var conditions by remember { mutableStateOf(listOf<StartCondition>()) }
    val harnesses = rememberHarnesses()
    val supportsQuota = harnesses.firstOrNull { it.id == profile?.harness }?.capabilities?.quota ?: false
    var cron by remember { mutableStateOf(CronDraft.default(supportsQuota)) }
    var cronValid by remember { mutableStateOf(false) }
    val branches = rememberBranches(folder?.takeIf { !it.plain }?.id)
    val worktree = folder != null && !folder.plain

    LaunchedEffect(route.uris) {
        for (uri in route.uris) launch {
            uploading++
            try { files += uploadUri(context, uri) } catch (e: HomeException) { Graph.toast(e.message ?: "Upload failed") } finally { uploading-- }
        }
    }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents()) { uris ->
        for (uri in uris) scope.launch {
            uploading++
            try { files += uploadUri(context, uri) } catch (e: HomeException) { Graph.toast(e.message ?: "Upload failed") } finally { uploading-- }
        }
    }

    fun spec(): JsonObject = buildJsonObject {
        put("text", text.trim())
        put("attachments", buildJsonArray { for (f in files) add(LpJson.encodeToJsonElement(FileAttachment.serializer(), f)) })
        profile?.let { p -> put("profile", p.id); p.harness?.let { put("harness", it) } }
        model.trim().takeIf { it.isNotEmpty() }?.let { put("model", it) }
        effort.trim().takeIf { it.isNotEmpty() }?.let { put("effort", it) }
        put("permission_mode", permission)
        put("allow_paid_usage", false)
        put("workspace_id", workspace)
        put("presets", JsonArray(chosen.map { kotlinx.serialization.json.JsonPrimitive(it) }))
        if (folder != null) {
            put("target", buildJsonObject { put("kind", "project"); put("project_id", folder.id) })
            if (!folder.plain) put("worktree", buildJsonObject {
                put("base", base?.let { kotlinx.serialization.json.JsonPrimitive(it) } ?: JsonNull)
                put("into", into?.takeIf { whenDone != "read_only" }?.let { kotlinx.serialization.json.JsonPrimitive(it) } ?: JsonNull)
                put("include_changes", false); put("when_done", whenDone)
            })
        } else put("target", buildJsonObject { put("kind", "temp") })
        runnerId?.let { put("runner_id", it) }
        put("tools_off", JsonArray(toolsOff.map { kotlinx.serialization.json.JsonPrimitive(it) }))
        if (toolsOn.isNotEmpty()) put("tools_on", JsonArray(toolsOn.map { kotlinx.serialization.json.JsonPrimitive(it) }))
    }

    val timingError = when (timing) {
        "later" -> if (conditions.isEmpty()) "Add a start condition, or choose Launch now" else conditionsError(conditions)
        "repeat" -> if (!cronValid) cron.error(supportsQuota) ?: "Fix the schedule" else null
        else -> null
    }

    /** Start later (`POST /api/launch/schedules`) and Repeat (`POST /api/launch/crons`): sent once; an unclear answer is shown, never repeated. */
    fun schedule() {
        val body = if (timing == "repeat") cronBody(spec(), cron) else buildJsonObject { put("spec", spec()); put("conditions", JsonArray(conditions.map { it.json() })) }
        val path = if (timing == "repeat") "/api/launch/crons" else "/api/launch/schedules"
        val o = Outgoing(Sends.newKey(), text.trim(), "POST", path, body)
        state = o
        scope.launch {
            val r = Sends.deliver(o)
            state = r
            if (r.state == SendState.Sent) {
                Graph.cache.writeText("draft-$draftKey", "")
                Graph.toast(if (timing == "repeat") "Routine created" else "Scheduled")
                Graph.nav.replace(Route.Schedules)
            }
        }
    }

    fun launch() {
        val o = Outgoing(Sends.newKey(), text.trim(), "POST", "/api/sessions", spec(), protected = true)
        state = o
        scope.launch {
            val r = Sends.deliver(o)
            state = r
            val session = Sends.launched(r)
            if (session != null) {
                Graph.cache.writeText("draft-$draftKey", "")
                repo.invalidate("sessions")
                Graph.nav.replace(Route.Agent(session.id, text.lineSequence().first().take(80)))
            }
        }
    }

    Column(Modifier.fillMaxSize().background(c.paper)) {
        ScreenBar("New agent", onBack = { Graph.nav.back() }) {
            TextButton(onClick = { openInBrowser(context, "/agents?ws=$workspace&share_text=" + java.net.URLEncoder.encode(text, "UTF-8")) }) { Text("More ↗", fontSize = Type.small) }
        }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(16.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            OutlinedTextField(
                text, { text = it; scope.launch { Graph.cache.writeText("draft-$draftKey", it) } },
                Modifier.fillMaxWidth().heightIn(min = 140.dp), placeholder = { Text("What should the agent do?") }, shape = RoundedCornerShape(10.dp),
            )
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                SmallButton("clip", "Attach") { pick.launch("*/*") }
                TaskRefButton { ref ->
                    text = if (text.isBlank()) "$ref " else "${text.trimEnd()} $ref "
                    scope.launch { Graph.cache.writeText("draft-$draftKey", text) }
                }
                for (f in files.toList()) AssistChip(onClick = { files.remove(f) }, label = { Text("${f.name} ✕", fontSize = Type.small, maxLines = 1) })
                if (uploading > 0) AssistChip(onClick = {}, label = { Text("Uploading…", fontSize = Type.small) })
            }
            Choice("Folder", folder?.name ?: "No folder (temporary)", listOf<Pair<String?, String>>(null to "No folder (temporary)") + folders.map { it.id to it.name }) { folderId = it }
            if (folder != null && !folder.plain) Choice("When done", WHEN_DONE.firstOrNull { it.first == whenDone }?.second ?: whenDone, WHEN_DONE.map { it.first to it.second }) { whenDone = it }
            if (profiles.isNotEmpty()) Choice("Profile", profile?.name ?: "Default", profiles.map { it.id to (it.name + (it.harness?.let { h -> " · $h" } ?: "")) }) { profileId = it }
            if (worktree) {
                RunInChoice(branches, base) { base = it; into = null }
                if (whenDone != "read_only") IntoChoice(branches, base, into) { into = it }
            }
            Choice("Permissions", PERMISSIONS.firstOrNull { it.first == permission }?.second ?: permission, PERMISSIONS.map { it.first to it.second }) { permission = it }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(model, { model = it }, Modifier.weight(1f), label = { Text("Model") }, placeholder = { Text(profile?.model ?: "Default") }, singleLine = true)
                OutlinedTextField(effort, { effort = it }, Modifier.width(120.dp), label = { Text("Effort") }, placeholder = { Text(profile?.effort ?: "Default") }, singleLine = true)
            }
            val agentPresets = presets.filter { it.agent }
            if (agentPresets.isNotEmpty()) Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text("Presets", fontSize = Type.small, color = c.ink3)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    for (p in agentPresets) FilterChip(selected = p.id in chosen, onClick = { chosen = if (p.id in chosen) chosen - p.id else chosen + p.id }, label = { Text(p.label, fontSize = Type.small) })
                }
            }
            RunnerChoice(runnerId) { runnerId = it }
            ToolsChoice(workspace, folder?.id, toolsOff, toolsOn) { off, on -> toolsOff = off; toolsOn = on }
            Choice("When", TIMINGS.first { it.first == timing }.second, TIMINGS) { t ->
                timing = t
                if (t != "later") conditions = emptyList()
                if (t == "repeat") cron = CronDraft.default(supportsQuota)
            }
            when (timing) {
                "later" -> StartConditions(conditions, profile?.harness, agents(workspace, sessions, projects), onChange = { conditions = it })
                "repeat" -> CronEditor(cron, harnesses.firstOrNull { it.id == profile?.harness }?.name ?: "The agent", supportsQuota, onChange = { cron = it }, onValid = { cronValid = it })
            }
            Muted("Paid usage stays off. Context (references, files, traces, topics, folios, skills) and the cost limit are in More ↗.")
        }
        HorizontalDivider(color = c.line2)
        Column(Modifier.background(c.chrome).navigationBarsPadding().imePadding().padding(horizontal = 16.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            state?.let { o ->
                when (o.state) {
                    SendState.Sending -> Muted(if (timing == "now") "Launching…" else if (timing == "repeat") "Creating…" else "Scheduling…")
                    SendState.NotSent -> Text("Not launched: ${o.error ?: "no connection"}", fontSize = Type.small, color = c.danger)
                    SendState.Uncertain -> Text("No answer from Home: check ${if (timing == "now") "Agents" else "Schedules"} before trying again", fontSize = Type.small, color = c.attn)
                    SendState.Sent -> {}
                }
            }
            timingError?.let { Text(it, fontSize = Type.small, color = c.attn) }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                Button(
                    onClick = { if (timing == "now") launch() else schedule() },
                    enabled = text.isNotBlank() && uploading == 0 && timingError == null && state?.state != SendState.Sending && state?.state != SendState.Uncertain,
                    modifier = Modifier.heightIn(min = 48.dp),
                ) {
                    LpIcon(when (timing) { "later" -> "clock"; "repeat" -> "refresh"; else -> "play" }, size = 14.dp, color = androidx.compose.ui.graphics.Color.White)
                    Text(when (timing) { "later" -> "  Schedule"; "repeat" -> "  Create routine"; else -> "  Launch" }, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
}

/** A labelled choice: its value as a button that opens the options. */
@Composable
fun <T> Choice(label: String, value: String, options: List<Pair<T, String>>, onPick: (T) -> Unit) {
    val c = LocalLp.current
    var open by remember { mutableStateOf(false) }
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(label, fontSize = Type.small, color = c.ink3)
        Box {
            OutlinedButton(onClick = { open = true }, modifier = Modifier.fillMaxWidth().heightIn(min = 44.dp), shape = RoundedCornerShape(8.dp)) {
                Text(value, Modifier.weight(1f), fontSize = Type.body, color = c.ink, maxLines = 1)
                LpIcon("chev", size = 12.dp)
            }
            DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
                for ((id, name) in options) DropdownMenuItem(text = { Text(name) }, onClick = { open = false; onPick(id) })
            }
        }
    }
}


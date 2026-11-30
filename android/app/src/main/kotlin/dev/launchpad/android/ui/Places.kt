package dev.launchpad.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.launchpad.android.Graph
import dev.launchpad.android.data.LpJson
import dev.launchpad.android.data.Sends
import dev.launchpad.android.data.agentRow
import dev.launchpad.android.data.str
import dev.launchpad.android.gen.Checklist
import dev.launchpad.android.gen.CronAgent
import dev.launchpad.android.gen.Entry
import dev.launchpad.android.gen.Oracle
import dev.launchpad.android.gen.ScheduledLaunch
import dev.launchpad.android.gen.TerminalInfo
import dev.launchpad.android.gen.Topic
import dev.launchpad.android.net.HomeException
import kotlinx.coroutines.launch
import kotlinx.serialization.KSerializer
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.net.URLEncoder

private fun enc(s: String) = URLEncoder.encode(s, "UTF-8").replace("+", "%20")

/** A read of a page: the saved copy at once (`stale` until Home answers), then Home's; `reload` asks again. */
class Read<T>(val value: T?, val error: String?, val stale: Boolean, val reload: () -> Unit)

/**
 * Reads `path` for a page: drawn from the scoped cache under `key` first, refreshed from Home now and whenever the
 * bus touches one of `topics` (Repository.ticks). Offline, the saved copy stays with `stale`.
 */
@Composable
fun <T> rememberRead(key: String, path: String, serializer: KSerializer<T>, vararg topics: String): Read<T> {
    var value by remember(key) { mutableStateOf(Graph.cache.read(key, serializer)) }
    var error by remember(key) { mutableStateOf<String?>(null) }
    var stale by remember(key) { mutableStateOf(true) }
    var nonce by remember(key) { mutableIntStateOf(0) }
    val tick by Graph.repo.ticks.collectAsStateWithLifecycle()
    val touched = topics.sumOf { tick[it] ?: 0 }
    androidx.compose.runtime.DisposableEffect(key) {
        val stops = topics.map { Graph.stream.watch(it) }
        onDispose { stops.forEach { it() } }
    }
    LaunchedEffect(key, path, nonce, touched) {
        try {
            val v = Graph.home.get(path, serializer)
            value = v; error = null; stale = false
            Graph.cache.write(key, serializer, v)
        } catch (e: HomeException) {
            error = e.message
        }
    }
    return Read(value, error, stale, { nonce++ })
}

/** A page's own state line: loading, offline with a saved copy, or Home's error. */
@Composable
fun ReadState(r: Read<*>, what: String) {
    when {
        r.value == null && r.error == null -> Muted("Loading $what…", Modifier.padding(16.dp))
        r.value == null -> Banner("Could not load $what: ${r.error}", "Retry", r.reload)
        r.error != null -> Banner("Showing a saved copy: ${r.error}", "Retry", r.reload)
    }
}

/** A detail page: its bar, then a scrolling column. */
@Composable
fun Page(title: String, actions: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit = {}, content: LazyListScope.() -> Unit) {
    val c = LocalLp.current
    Column(Modifier.fillMaxSize().background(c.paper)) {
        ScreenBar(title, onBack = { Graph.nav.back() }, actions = actions)
        LazyColumn(Modifier.weight(1f).fillMaxWidth(), contentPadding = PaddingValues(bottom = 24.dp), content = content)
    }
}

/** A record's row: title, one line, a state at the end; one tap opens it. */
@Composable
fun RecordRow(icon: String, title: String, line: String = "", state: String = "", attn: Boolean = false, onClick: (() -> Unit)? = null, below: @Composable ColumnScope.() -> Unit = {}) {
    val c = LocalLp.current
    Column {
        Row(
            Modifier.fillMaxWidth().let { if (onClick != null) it.clickable(role = Role.Button, onClick = onClick) else it }.heightIn(min = 52.dp).padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            LpIcon(icon, Modifier.padding(top = 2.dp), color = if (attn) c.attn else c.ink3)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(title, fontSize = Type.body, fontWeight = FontWeight.Medium, color = c.ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
                if (line.isNotBlank()) Text(line, fontSize = Type.small, color = c.ink3, maxLines = 2, overflow = TextOverflow.Ellipsis)
                below()
            }
            if (state.isNotBlank()) Text(state, fontSize = Type.small, color = if (attn) c.attn else c.ink3, fontWeight = if (attn) FontWeight.SemiBold else FontWeight.Normal)
        }
        HorizontalDivider(color = c.line2)
    }
}

/** A button that asks before it runs a destructive action (the web's `ConfirmButton`). */
@Composable
fun ConfirmAction(label: String, question: String, onConfirm: () -> Unit) {
    var asking by remember { mutableStateOf(false) }
    SmallButton(null, label) { asking = true }
    if (asking) AlertDialog(
        onDismissRequest = { asking = false },
        text = { Text(question) },
        confirmButton = { Button(onClick = { asking = false; onConfirm() }) { Text(label) } },
        dismissButton = { TextButton(onClick = { asking = false }) { Text("Cancel") } },
    )
}

// ------------------------------------------------------------------------------------------------ More

/** More (web/src/mobile/MoreView.tsx): every place without a tab, each with what waits there. */
@Composable
fun MoreScreen() {
    val repo = Graph.repo
    val workspace by repo.workspaceId.collectAsStateWithLifecycle()
    val today by repo.today.collectAsStateWithLifecycle()
    val folios by repo.folios.collectAsStateWithLifecycle()
    val failed = dev.launchpad.android.data.todayOf(today, workspace).count { it.kind == "routine" }
    val unsent = folios.sumOf { it.unsent.toInt() }
    val unseen = rememberRead("knowledge-unseen", "/api/knowledge/unseen", MapSerializer(String.serializer(), Int.serializer()), "kb").value?.get(workspace) ?: 0
    val setup = rememberRead("setup-checklist", "/api/setup/checklist", Checklist.serializer()).value?.required_left?.toInt() ?: 0
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        PlaceRow("clock", "Schedules", if (failed > 0) "$failed failed" else null, attn = failed > 0) { Graph.nav.open(Route.Schedules) }
        PlaceRow("folder", "Folders") { Graph.nav.open(Route.Folders) }
        PlaceRow("folio", "Folios", if (unsent > 0) "$unsent unsent" else null) { Graph.nav.open(Route.Folios) }
        PlaceRow("tag", "Topics") { Graph.nav.open(Route.Topics) }
        PlaceRow("book", "Knowledge", if (unseen > 0) "$unseen new" else null) { Graph.nav.open(Route.Knowledge) }
        // Home on a Space runs terminals on its runners (`useTerminalsHere`: the role is home).
        PlaceRow("term", "Terminals") { Graph.nav.open(Route.Terminals) }
        PlaceRow("link", "Go to a link or ID") { Graph.nav.goTo = true }
        PlaceRow("sliders", "Settings") { Graph.nav.open(Route.Settings) }
        if (setup > 0) PlaceRow("check", "Finish setup", "$setup step${if (setup == 1) "" else "s"} left", attn = true) { Graph.nav.open(Route.Setup) }
    }
}

// ------------------------------------------------------------------------------------------------ Folios

/** Folios (web/src/features/folios/FoliosView.tsx): the workspace's folios, newest first, and the archived ones. */
@Composable
fun FoliosScreen() {
    val c = LocalLp.current
    val folios by Graph.repo.folios.collectAsStateWithLifecycle()
    val workspace by Graph.repo.workspaceId.collectAsStateWithLifecycle()
    var archived by rememberSaveable { mutableStateOf(false) }
    // Home lists archived folios apart (`?archived=true`); the shared list holds the active ones.
    val old = if (archived) rememberRead("folios-archived-$workspace", "/api/folios/${enc(workspace)}?archived=true", ListSerializer(dev.launchpad.android.gen.Folio.serializer()), "folios").value.orEmpty() else emptyList()
    val shown = remember(folios, old, archived) { (if (archived) old else folios.filter { it.archived_at == null }).sortedByDescending { it.updated_at } }
    Page("Folios") {
        item {
            Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                FilterChip(selected = !archived, onClick = { archived = false }, label = { Text("Active", fontSize = Type.small) })
                FilterChip(selected = archived, onClick = { archived = true }, label = { Text("Archived", fontSize = Type.small) })
            }
            HorizontalDivider(color = c.line2)
        }
        if (shown.isEmpty()) item { EmptyState("folio", if (archived) "No archived folio." else "No folio in this workspace yet.") }
        items(shown, key = { it.id }) { f ->
            val unsent = f.unsent.toInt()
            val open = f.open.toInt()
            RecordRow(
                "folio", f.title, listOfNotNull(f.kind, f.status, "rev ${f.rev.toInt()}", ago(f.updated_at)).joinToString(" · "),
                when { unsent > 0 -> "$unsent unsent"; open > 0 -> "$open open"; else -> "" }, attn = unsent > 0,
                onClick = { Graph.nav.open(Route.FolioReader(f.slug, f.title)) },
            ) { f.summary?.takeIf { it.isNotBlank() }?.let { Text(it, fontSize = Type.small, color = c.ink2, maxLines = 2, overflow = TextOverflow.Ellipsis) } }
        }
    }
}

// ------------------------------------------------------------------------------------------------ Schedules

/** Schedules (web/src/features/schedules/SchedulesView.tsx): Routines · Launches · Oracles, with their main actions. */
@Composable
fun SchedulesScreen() {
    val c = LocalLp.current
    val workspace by Graph.repo.workspaceId.collectAsStateWithLifecycle()
    val bots by Graph.repo.bots.collectAsStateWithLifecycle()
    val context = LocalContext.current
    var tab by rememberSaveable { mutableStateOf("routines") }
    val crons = rememberRead("crons", "/api/launch/crons", ListSerializer(CronAgent.serializer()), "crons")
    val launches = rememberRead("schedules", "/api/launch/schedules", ListSerializer(ScheduledLaunch.serializer()), "schedules")
    val oracles = rememberRead("oracles-$workspace", "/api/oracles/${enc(workspace)}", ListSerializer(OracleItem.serializer()), "oracles")
    val mineBots = bots.filter { it.workspace_id == workspace }.map { it.id }.toSet()
    val today by Graph.repo.today.collectAsStateWithLifecycle()
    val failing = remember(today, workspace) { dev.launchpad.android.data.todayOf(today, workspace).filter { it.kind == "routine" }.map { it.record }.toSet() }
    Page("Schedules", actions = { TextButton(onClick = { openInBrowser(context, "/schedules?tab=$tab&ws=$workspace") }) { Text("↗", fontSize = Type.title) } }) {
        item {
            Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                for ((id, label) in listOf("routines" to "Routines", "launches" to "Launches", "oracles" to "Oracles")) FilterChip(selected = tab == id, onClick = { tab = id }, label = { Text(label, fontSize = Type.small) })
            }
            HorizontalDivider(color = c.line2)
        }
        when (tab) {
            "routines" -> {
                item { ReadState(crons, "routines") }
                val list = crons.value.orEmpty().filter { it.spec.workspace_id == workspace || (it.bot_id != null && it.bot_id in mineBots) }
                if (crons.value != null && list.isEmpty()) item { EmptyState("clock", "No routine in this workspace.") }
                items(list, key = { it.id }) { r ->
                    // A failed last run is a Today item of kind routine on Home's side (its record is the routine).
                    val failed = failing.contains(r.id)
                    RecordRow(
                        "clock", r.title.ifBlank { r.spec.text.lineSequence().firstOrNull() ?: "Routine" },
                        listOfNotNull(r.schedule.takeIf { it.isNotBlank() }, r.next_run_at?.let { "next ${when_(it)}" }, r.last_outcome?.takeIf { it.isNotBlank() }).joinToString(" · "),
                        if (r.paused) "Paused" else if (failed) "Failed" else "", attn = failed,
                    ) {
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.padding(top = 4.dp)) {
                            SmallButton("play", "Run now") { Graph.scope.launch { Sends.action("routine.run", mapOf("id" to r.id), done = "Started"); crons.reload() } }
                            SmallButton(null, if (r.paused) "Resume" else "Pause") { Graph.scope.launch { Sends.action("routine.update", mapOf("id" to r.id), buildJsonObject { put("paused", !r.paused) }); crons.reload() } }
                        }
                    }
                }
            }
            "launches" -> {
                item { ReadState(launches, "scheduled launches") }
                val list = launches.value.orEmpty().filter { (it.spec.workspace_id ?: workspace) == workspace && it.status != "started" && it.status != "cancelled" }
                if (launches.value != null && list.isEmpty()) item { EmptyState("clock", "No scheduled launch.") }
                items(list, key = { it.id }) { s ->
                    RecordRow("clock", s.title.ifBlank { s.spec.text.lineSequence().firstOrNull() ?: "Launch" }, listOfNotNull(s.status, s.ready_at?.let { "at ${when_(it)}" }, s.error).joinToString(" · "), attn = s.error != null) {
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.padding(top = 4.dp)) {
                            SmallButton("play", "Start now") { Graph.scope.launch { Sends.action("schedule.start", mapOf("id" to s.id), done = "Started"); launches.reload() } }
                            ConfirmAction("Cancel", "Cancel this scheduled launch?") { Graph.scope.launch { Sends.action("schedule.cancel", mapOf("id" to s.id), done = "Cancelled"); launches.reload() } }
                        }
                    }
                }
            }
            else -> {
                item { ReadState(oracles, "oracles") }
                val list = oracles.value.orEmpty().map { it.oracle }
                if (oracles.value != null && list.isEmpty()) item { EmptyState("eye", "No oracle in this workspace.") }
                items(list, key = { it.slug }) { o ->
                    RecordRow("eye", o.meta?.title?.takeIf { it.isNotBlank() } ?: o.slug, o.meta?.description ?: "", if (o.paused) "Paused" else if (o.problems.isNotEmpty()) "Broken" else "", attn = o.problems.isNotEmpty()) {
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.padding(top = 4.dp)) {
                            // The web's Test now: runs it again with the parameters of its last evaluation.
                            if (o.problems.isEmpty()) SmallButton("play", "Test now") { Graph.scope.launch { if (Sends.action("oracle.test", mapOf("workspace" to workspace, "slug" to o.slug), buildJsonObject {}, done = "Tested")) oracles.reload() } }
                            SmallButton(null, if (o.paused) "Resume" else "Pause") { Graph.scope.launch { Sends.action(if (o.paused) "oracle.resume" else "oracle.pause", mapOf("workspace" to workspace, "slug" to o.slug)); oracles.reload() } }
                        }
                    }
                }
            }
        }
    }
}

/** A date for lists ("today 14:05", "Mon 9:00", "12 Dec"), never seconds (web/src/lib/format.ts `when`). */
fun when_(ms: Double): String {
    val now = java.util.Calendar.getInstance()
    val at = java.util.Calendar.getInstance().apply { timeInMillis = ms.toLong() }
    val time = java.text.SimpleDateFormat("H:mm", java.util.Locale.US).format(at.time)
    val days = ((ms - now.timeInMillis) / 86_400_000.0)
    return when {
        now.get(java.util.Calendar.YEAR) == at.get(java.util.Calendar.YEAR) && now.get(java.util.Calendar.DAY_OF_YEAR) == at.get(java.util.Calendar.DAY_OF_YEAR) -> "today $time"
        kotlin.math.abs(days) < 6 -> java.text.SimpleDateFormat("EEE", java.util.Locale.US).format(at.time) + " $time"
        else -> java.text.SimpleDateFormat("d MMM", java.util.Locale.US).format(at.time)
    }
}

// ------------------------------------------------------------------------------------------------ Folders

/** Folders (web/src/features/projects/ProjectsView.tsx): the workspace's folders, pinned first. */
@Composable
fun FoldersScreen() {
    val workspace by Graph.repo.workspaceId.collectAsStateWithLifecycle()
    val projects by Graph.repo.projects.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val list = remember(projects, workspace) { projects.filter { it.workspace_id == workspace && !it.is_temp && it.bot == null }.sortedWith(compareByDescending<dev.launchpad.android.gen.Project> { it.pinned }.thenBy { it.name.lowercase() }) }
    Page("Folders", actions = { SmallButton("plus", "Add ↗") { openInBrowser(context, "/projects?ws=$workspace") } }) {
        if (list.isEmpty()) item { EmptyState("folder", "No folder in this workspace yet.") }
        items(list, key = { it.id }) { p ->
            RecordRow("folder", p.name, p.gh_repo ?: p.remote_url ?: p.path, when { p.plain -> "Plain"; p.home_git -> "Home Git"; else -> "" }, onClick = { Graph.nav.open(Route.Folder(p.id, p.name)) })
        }
    }
}

/** A folder (web/src/features/projects/ProjectPage.tsx): what it is, its agents, Launch here; Files open in the browser. */
@Composable
fun FolderScreen(route: Route.Folder) {
    val c = LocalLp.current
    val context = LocalContext.current
    val projects by Graph.repo.projects.collectAsStateWithLifecycle()
    val sessions by Graph.repo.sessions.collectAsStateWithLifecycle()
    val workspace by Graph.repo.workspaceId.collectAsStateWithLifecycle()
    val p = projects.firstOrNull { it.id == route.id }
    val mine = remember(sessions, route.id) { sessions.filter { it.project_id == route.id && it.status != "closed" && it.launch_spec.bot == null }.sortedByDescending { it.status_since } }
    Page(p?.name ?: route.title.ifBlank { "Folder" }, actions = { SmallButton("play", "Launch", filled = true) { Graph.nav.open(Route.Composer(projectId = route.id)) } }) {
        item {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (p == null) Muted("This folder is not in the list.")
                p?.let {
                    if (it.description.isNotBlank()) Text(it.description, fontSize = Type.body, color = c.ink2)
                    Field("Path", it.path)
                    (it.gh_repo ?: it.remote_url)?.let { r -> Field("Remote", r) }
                    if (!it.plain) Field("When done", WHEN_DONE.firstOrNull { w -> w.first == it.when_done }?.second ?: it.when_done.ifBlank { "Keep the branch" })
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        SmallButton("file", "Files ↗") { openInBrowser(context, "/projects/${enc(route.id)}/code?ws=$workspace") }
                        SmallButton("sliders", "Settings ↗") { openInBrowser(context, "/projects/${enc(route.id)}?ws=$workspace") }
                    }
                }
            }
        }
        item { Heading("Agents", mine.size) }
        items(mine, key = { it.id }) { ConversationListRow(agentRow(it)) }
    }
}

// ------------------------------------------------------------------------------------------------ Topics

/** Topics (web/src/features/topics/TopicsView.tsx): the workspace's topics and New topic. */
@Composable
fun TopicsScreen() {
    val workspace by Graph.repo.workspaceId.collectAsStateWithLifecycle()
    val topics = rememberRead("topics-$workspace", "/api/topics?workspace=${enc(workspace)}", ListSerializer(Topic.serializer()), "topics")
    var creating by remember { mutableStateOf(false) }
    Page("Topics", actions = { SmallButton("plus", "New topic") { creating = true } }) {
        item { ReadState(topics, "topics") }
        val list = topics.value.orEmpty().sortedBy { it.name.lowercase() }
        if (topics.value != null && list.isEmpty()) item { EmptyState("tag", "No topic yet.") }
        items(list, key = { it.id }) { t -> RecordRow("tag", t.name, "${t.session_ids.size} session${if (t.session_ids.size == 1) "" else "s"}", onClick = { Graph.nav.open(Route.Topic(t.id, t.name)) }) }
    }
    if (creating) NameDialog("New topic", "", "Create", { creating = false }) { name ->
        Graph.scope.launch { if (Sends.action("topic.create", input = buildJsonObject { put("workspace_id", workspace); put("name", name) }, done = "Created")) topics.reload() }
    }
}

/** A topic: its sessions (agents and chats), Rename and Delete. */
@Composable
fun TopicScreen(route: Route.Topic) {
    val sessions by Graph.repo.sessions.collectAsStateWithLifecycle()
    val topic = rememberRead("topic-${route.id}", "/api/topics/${enc(route.id)}", Topic.serializer(), "topics")
    var renaming by remember { mutableStateOf(false) }
    val t = topic.value
    Page(t?.name ?: route.title, actions = {
        SmallButton("pencil", "Rename") { renaming = true }
        ConfirmAction("Delete", Dev.confirm("topic.delete") ?: "Delete this topic?") { Graph.scope.launch { if (Sends.action("topic.delete", mapOf("id" to route.id), done = "Deleted")) Graph.nav.back() } }
    }) {
        item { ReadState(topic, "the topic") }
        val members = t?.session_ids.orEmpty().mapNotNull { id -> sessions.firstOrNull { it.id == id } }.sortedByDescending { it.status_since }
        if (t != null && members.isEmpty()) item { EmptyState("tag", "No session in this topic.") }
        items(members, key = { it.id }) { s -> ConversationListRow(agentRow(s)) { Graph.nav.open(Links.sessionRoute(s.id, dev.launchpad.android.data.titleOf(s))) } }
    }
    if (renaming) NameDialog("Rename topic", t?.name ?: "", "Rename", { renaming = false }) { name ->
        Graph.scope.launch { if (Sends.action("topic.rename", mapOf("id" to route.id), buildJsonObject { put("name", name) }, done = "Renamed")) topic.reload() }
    }
}

/** The action list's own confirmation texts. */
object Dev {
    fun confirm(action: String): String? = dev.launchpad.android.gen.Actions.get(action)?.confirm
}

@Composable
fun NameDialog(title: String, initial: String, confirm: String, onClose: () -> Unit, onDone: (String) -> Unit) {
    var text by remember { mutableStateOf(initial) }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(title) },
        text = { OutlinedTextField(text, { text = it }, singleLine = true) },
        confirmButton = { Button(onClick = { onClose(); onDone(text.trim()) }, enabled = text.isNotBlank()) { Text(confirm) } },
        dismissButton = { TextButton(onClick = onClose) { Text("Cancel") } },
    )
}

// ------------------------------------------------------------------------------------------------ Knowledge

/** One row of `GET /api/oracles/{ws}` (`oracle_views::ListItem`): the oracle and its last outcomes. */
@kotlinx.serialization.Serializable
private data class OracleItem(val oracle: Oracle = Oracle())

@kotlinx.serialization.Serializable
private data class KbNotes(val workspace_id: String = "", val version: Double = 0.0, val files: List<Entry> = emptyList(), val seen: Double = 0.0)

/** Knowledge (web/src/features/knowledge/KnowledgeView.tsx): the workspace's notes, INDEX.md first; a tap reads one. */
@Composable
fun KnowledgeScreen() {
    val workspace by Graph.repo.workspaceId.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val notes = rememberRead("kb-$workspace", "/api/knowledge/${enc(workspace)}", KbNotes.serializer(), "kb")
    val unseen = rememberRead("knowledge-unseen", "/api/knowledge/unseen", MapSerializer(String.serializer(), Int.serializer()), "kb")
    val newCount = unseen.value?.get(workspace) ?: 0
    Page("Knowledge", actions = {
        // The web's Mark seen: up to the newest change (`{change}`), which clears More's count.
        if (newCount > 0) SmallButton("check", "Mark $newCount seen") {
            Graph.scope.launch {
                try {
                    val changes = (Graph.home.getJson("/api/knowledge/${enc(workspace)}/changes") as? kotlinx.serialization.json.JsonObject)?.get("changes") as? kotlinx.serialization.json.JsonArray
                    val newest = (changes?.firstOrNull() as? kotlinx.serialization.json.JsonObject)?.get("id")?.let { (it as? kotlinx.serialization.json.JsonPrimitive)?.content?.toDoubleOrNull()?.toLong() }
                    if (newest != null) { Graph.home.write("POST", "/api/knowledge/${enc(workspace)}/seen", buildJsonObject { put("change", newest) }); unseen.reload() }
                } catch (e: HomeException) { Graph.toast(e.message ?: "Not saved") }
            }
        }
        TextButton(onClick = { openInBrowser(context, "/knowledge?ws=$workspace") }) { Text("↗", fontSize = Type.title) }
    }) {
        item { ReadState(notes, "the knowledge base") }
        val files = notes.value?.files.orEmpty().filter { it.path.endsWith(".md") }.sortedWith(compareBy<Entry> { it.path != "INDEX.md" }.thenBy { it.path })
        if (notes.value != null && files.isEmpty()) item { EmptyState("book", "No note yet.") }
        items(files, key = { it.path }) { f -> RecordRow("book", f.path.removeSuffix(".md"), onClick = { Graph.nav.open(Route.KnowledgeNote(f.path)) }) }
    }
}

/** One note of the knowledge base, rendered; links to other notes open here. */
@Composable
fun KnowledgeNoteScreen(route: Route.KnowledgeNote) {
    val workspace by Graph.repo.workspaceId.collectAsStateWithLifecycle()
    val key = "kb-$workspace-${route.path}"
    var text by remember(key) { mutableStateOf(Graph.cache.readText(key)) }
    var error by remember(key) { mutableStateOf<String?>(null) }
    LaunchedEffect(key) {
        try {
            val r = Graph.home.raw("GET", "/api/knowledge/${enc(workspace)}/file?path=${enc(route.path)}")
            if (r.status >= 400) error = runCatching { LpJson.parseToJsonElement(String(r.bytes)) }.getOrNull().str("error") ?: "Home answered ${r.status}"
            else { text = String(r.bytes); error = null; Graph.cache.writeText(key, String(r.bytes)) }
        } catch (e: HomeException) { error = e.message }
    }
    Page(route.path.removeSuffix(".md")) {
        item {
            if (error != null) Banner(if (text == null) "Could not load the note: $error" else "Showing a saved copy: $error")
            val t = text
            if (t == null && error == null) Muted("Loading…", Modifier.padding(16.dp))
            if (t != null) Markdown(kbLinks(t), Modifier.padding(16.dp))
        }
    }
}

/** `[[note]]` wiki links become links the app opens (`lp-kb:` resolved by `Links.open`). */
fun kbLinks(text: String): String = Regex("\\[\\[([^\\]|]+)(\\|([^\\]]+))?]]").replace(text) { m ->
    val target = m.groupValues[1].trim()
    val label = m.groupValues[3].ifBlank { target }
    "[$label](lp-kb:${target.removeSuffix(".md")}.md)"
}

// ------------------------------------------------------------------------------------------------ Terminals

/** Terminals (web/src/mobile/TerminalsView.tsx): the open terminals; typing in one opens it in the browser. */
@Composable
fun TerminalsScreen() {
    val context = LocalContext.current
    val workspace by Graph.repo.workspaceId.collectAsStateWithLifecycle()
    val list = rememberRead("terminals", "/api/terminals", ListSerializer(TerminalInfo.serializer()), "terminals")
    Page("Terminals", actions = { SmallButton("plus", "Open ↗") { openInBrowser(context, "/terminals?ws=$workspace") } }) {
        item { ReadState(list, "terminals") }
        item { Muted("Typing in a terminal opens it in the browser (its key bar and live stream are there).", Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) }
        val shown = list.value.orEmpty()
        if (list.value != null && shown.isEmpty()) item { EmptyState("term", "No terminal is open.") }
        items(shown, key = { it.id }) { t ->
            RecordRow("term", t.title.ifBlank { t.folder.ifBlank { t.cwd } }, listOfNotNull(t.place, t.branch, t.notice).joinToString(" · "), if (t.alive) "Running" else "Exited", onClick = { openInBrowser(context, "/terminals?ws=$workspace") }) {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.padding(top = 4.dp)) {
                    ConfirmAction("Close", "Close this terminal?") { Graph.scope.launch { runCatching { Graph.home.write("POST", "/api/terminals/${enc(t.id)}/close") }; list.reload() } }
                }
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------ Settings and setup

/** The settings pages of the web app; Appearance and This phone are on the phone, the others open in the browser. */
private val SETTINGS = listOf(
    Triple("sliders", "Workspace", "/settings/workspace"), Triple("preset", "Presets", "/settings/presets"), Triple("pr", "GitHub", "/settings/github"),
    Triple("agents", "Profiles", "/settings/profiles"), Triple("spark", "Usage", "/settings/usage"), Triple("term", "Home and runners", "/settings/runners"),
    Triple("gear", "Credentials", "/settings/credentials"), Triple("comment", "Slack", "/settings/slack"), Triple("link", "Connections", "/settings/connections"),
    Triple("window", "Devices", "/settings/devices"),
)

/** Settings (web/src/features/settings/SettingsView.tsx). */
@Composable
fun SettingsScreen() {
    val context = LocalContext.current
    val workspace by Graph.repo.workspaceId.collectAsStateWithLifecycle()
    val settings by Graph.store.settings.collectAsStateWithLifecycle()
    Page("Settings") {
        item { Heading("On this phone") }
        item {
            Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text("Appearance", fontSize = Type.small, color = LocalLp.current.ink3)
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    for ((id, label) in listOf("system" to "System", "light" to "Light", "dark" to "Dark")) FilterChip(
                        selected = settings.theme == id, onClick = { Graph.scope.launch { Graph.store.setSettings(Graph.store.settings.value.copy(theme = id)) } },
                        label = { Text(label, fontSize = Type.small) },
                    )
                }
            }
        }
        item { PlaceRow("window", "This phone", "Notifications, sign out") { Graph.nav.open(Route.ThisPhone) } }
        item { Heading("On Home (browser)") }
        items(SETTINGS, key = { it.third }) { (icon, label, path) -> PlaceRow(icon, "$label ↗") { openInBrowser(context, "$path?ws=$workspace") } }
    }
}

/** Finish setup (web/src/features/setup/SetupView.tsx): what is left; each step is done in the browser. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SetupScreen() {
    val context = LocalContext.current
    val list = rememberRead("setup-checklist", "/api/setup/checklist", Checklist.serializer())
    Page("Setup", actions = { TextButton(onClick = { openInBrowser(context, "/setup") }) { Text("↗", fontSize = Type.title) } }) {
        item { ReadState(list, "the checklist") }
        items(list.value?.items.orEmpty(), key = { it.id }) { s ->
            val done = s.state == "ready" || s.state == "unverified"
            RecordRow(if (done) "check" else "info", s.title, s.why, s.state, attn = !done && s.importance == "required", onClick = { openInBrowser(context, "/setup") })
        }
    }
}


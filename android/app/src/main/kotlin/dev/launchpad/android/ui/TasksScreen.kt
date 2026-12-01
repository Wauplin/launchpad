package dev.launchpad.android.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.layout.Box
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.TextButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.launchpad.android.Graph
import dev.launchpad.android.data.Sends
import dev.launchpad.android.gen.Task
import dev.launchpad.android.gen.TaskList
import dev.launchpad.android.net.HomeException
import kotlinx.coroutines.launch
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.net.URLEncoder

// Tasks (web/src/features/tasks/TasksView.tsx): the workspace's shared todo list and one task. The list has quick
// add and a done checkbox per row, with Done below. A task shows its title and notes as Markdown; Edit turns them
// into fields saved by Save, and + reveals the field that adds a link. Writes are the `task.*` actions. ⋯ → Send to…
// puts the task's ID (`lp:task/T-12`, which Home turns into a reference the agent reads) in a new agent's prompt or a
// chat's draft and opens it: nothing is sent until the owner sends it. `TaskRefButton` adds one to a message box.

private fun enc(s: String) = URLEncoder.encode(s, "UTF-8").replace("+", "%20")

private fun taskParams(workspace: String, task: String) = mapOf("workspace" to workspace, "task" to task)

/** A task's short ID as text: Home reads it in a message as a reference (`launchpad ref read lp:task/T-12`). */
fun taskRefText(short: String) = "lp:task/$short"

/** Adds a line to a message box's kept draft (`draft-<key>`), after what is already typed. */
private suspend fun appendDraft(key: String, line: String) {
    val cur = Graph.cache.readText("draft-$key").orEmpty()
    Graph.cache.writeText("draft-$key", if (cur.isBlank()) line else "${cur.trimEnd()}\n\n$line")
}

/** "#" in a message box: picks a task of the workspace (open ones first) and inserts its ID (`lp:task/T-12`). */
@Composable
fun TaskRefButton(onPick: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        GlyphButton("#", "Add a task as context", { open = true })
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            val workspace by Graph.repo.workspaceId.collectAsStateWithLifecycle()
            val list = rememberRead("tasks-$workspace", "/api/tasks/${enc(workspace)}", TaskList.serializer(), "tasks")
            val tasks = list.value?.tasks.orEmpty().sortedBy { it.done }.take(30)
            if (list.value == null) DropdownMenuItem(text = { Text("Loading tasks…") }, onClick = {}, enabled = false)
            else if (tasks.isEmpty()) DropdownMenuItem(text = { Text("No task") }, onClick = {}, enabled = false)
            for (t in tasks) DropdownMenuItem(
                text = { Text("${t.short} · ${t.title}", maxLines = 1, overflow = TextOverflow.Ellipsis, textDecoration = if (t.done) TextDecoration.LineThrough else null) },
                onClick = { open = false; onPick(taskRefText(t.short)) },
            )
        }
    }
}

/** Send to…: a new agent's composer, a recent chat or a bot's new chat, with the task's ID in the text; it only opens
 * the box (the web's Send to attaches the same reference as a chip). */
@Composable
private fun SendTaskDialog(t: Task, onDismiss: () -> Unit) {
    val workspace by Graph.repo.workspaceId.collectAsStateWithLifecycle()
    val bots by Graph.repo.bots.collectAsStateWithLifecycle()
    val threads by Graph.repo.threads.collectAsStateWithLifecycle()
    val mine = remember(bots, workspace) { bots.filter { it.workspace_id == workspace }.sortedBy { it.created_at } }
    val recent = remember(threads, mine) { threads.filter { th -> th.archived_at == null && mine.any { it.id == th.bot_id } }.sortedByDescending { it.created_at }.take(5) }
    val line = "Task ${t.short}: ${taskRefText(t.short)}"
    fun toChat(draftKey: String, route: Route) {
        onDismiss()
        Graph.scope.launch { appendDraft(draftKey, line); Graph.nav.open(route) }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Send ${t.short} to") },
        text = {
            androidx.compose.foundation.lazy.LazyColumn {
                item { Muted("Adds ${taskRefText(t.short)} to the text and opens the box. Nothing is sent until you send it.") }
                item { PlaceRow("play", "New agent", "The launch composer") { onDismiss(); Graph.nav.open(Route.Composer(text = line)) } }
                if (recent.isNotEmpty()) item { SectionTitle("Recent chats") }
                items(recent, key = { "t:${it.id}" }) { th ->
                    val name = mine.firstOrNull { it.id == th.bot_id }?.let { it.settings.name.ifBlank { it.slug } } ?: ""
                    PlaceRow("comment", th.title.ifBlank { name }, name) { toChat("bot-${th.bot_id}-${th.id}", Route.Conversation(th.bot_id, th.id, th.title.ifBlank { name })) }
                }
                if (mine.isNotEmpty()) item { SectionTitle("New chat with") }
                items(mine, key = { "b:${it.id}" }) { b -> PlaceRow("agents", b.settings.name.ifBlank { b.slug }) { toChat("new:${b.id}", Route.NewChat(b.id)) } }
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

/** A link as the list shows it: without its scheme and a trailing slash (the web's `linkLabel`). */
fun taskLinkLabel(url: String): String = url.replace(Regex("^https?://(www\\.)?"), "").removeSuffix("/")

/** The task list: quick add, open tasks (newest first), then Done. */
@Composable
fun TasksScreen() {
    val workspace by Graph.repo.workspaceId.collectAsStateWithLifecycle()
    val list = rememberRead("tasks-$workspace", "/api/tasks/${enc(workspace)}", TaskList.serializer(), "tasks")
    val tasks = list.value?.tasks.orEmpty()
    val open = tasks.filter { !it.done }
    val done = tasks.filter { it.done }
    var title by rememberSaveable { mutableStateOf("") }
    fun add() {
        val t = title.trim()
        if (t.isEmpty()) return
        title = ""
        Graph.scope.launch { if (Sends.action("task.add", mapOf("workspace" to workspace), buildJsonObject { put("title", t) })) list.reload() else title = t }
    }
    fun toggle(t: Task) {
        Graph.scope.launch { if (Sends.action("task.set", taskParams(workspace, t.short), buildJsonObject { put("done", !t.done) })) list.reload() }
    }
    Page("Tasks") {
        item {
            OutlinedTextField(
                title, { title = it }, Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp).semantics { contentDescription = "New task title" },
                placeholder = { Text("Add a task, then Enter") }, singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { add() }),
            )
        }
        item { ReadState(list, "tasks") }
        if (list.value != null && open.isEmpty()) item { EmptyState("check", "Nothing open. Type a title above to add a task.") }
        items(open, key = { it.id }) { t -> TaskRow(t, { toggle(t) }) }
        if (done.isNotEmpty()) item { SectionTitle("Done · ${done.size}") }
        items(done, key = { it.id }) { t -> TaskRow(t, { toggle(t) }) }
    }
}

@Composable
private fun TaskRow(t: Task, onToggle: () -> Unit) {
    val c = LocalLp.current
    Column {
        Row(
            Modifier.fillMaxWidth().clickable(role = Role.Button) { Graph.nav.open(Route.Task(t.short, t.title)) }.heightIn(min = 52.dp).padding(start = 4.dp, end = 12.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Checkbox(t.done, { onToggle() }, Modifier.semantics { contentDescription = if (t.done) "Reopen ${t.short}" else "Done: ${t.short}" })
            Text(
                t.title, Modifier.weight(1f), fontSize = Type.body, color = if (t.done) c.ink3 else c.ink, maxLines = 2, overflow = TextOverflow.Ellipsis,
                textDecoration = if (t.done) TextDecoration.LineThrough else null,
            )
            if (t.links.isNotEmpty()) LpIcon("link", size = 12.dp)
            Text(t.short, fontSize = Type.small, color = c.ink3)
        }
        HorizontalDivider(color = c.line2)
    }
}

/** One task: Markdown title and notes, the done checkbox, links; Edit and Delete in the bar, Send to… and Copy link in ⋯. */
@Composable
fun TaskScreen(route: Route.Task) {
    val workspace by Graph.repo.workspaceId.collectAsStateWithLifecycle()
    val c = LocalLp.current
    val task = rememberRead("task-$workspace-${route.id}", "/api/tasks/${enc(workspace)}/${enc(route.id)}", Task.serializer(), "tasks")
    val t = task.value
    var editing by rememberSaveable(route.id) { mutableStateOf(false) }
    var menu by remember { mutableStateOf(false) }
    var sending by remember { mutableStateOf(false) }
    val context = LocalContext.current
    if (sending && t != null) SendTaskDialog(t) { sending = false }
    Page(t?.short ?: route.id, actions = {
        if (t != null) {
            if (!editing) SmallButton("pencil", "Edit") { editing = true }
            Spacer(Modifier.size(6.dp))
            ConfirmAction("Delete", Dev.confirm("task.delete") ?: "Delete this task?") {
                Graph.scope.launch { if (Sends.action("task.delete", taskParams(workspace, t.short), done = "Deleted")) Graph.nav.back() }
            }
            Box {
                IconAction("more", "Task actions", { menu = true })
                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                    DropdownMenuItem(text = { Text("Send to…") }, onClick = { menu = false; sending = true })
                    DropdownMenuItem(text = { Text("Copy link") }, onClick = { menu = false; copyText(context, "Link", taskRefText(t.short)) })
                }
            }
        }
    }) {
        item { ReadState(task, "the task") }
        if (t == null) return@Page
        item {
            Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                if (editing) TaskEditor(workspace, t, onClose = { editing = false; task.reload() })
                else {
                    Row(verticalAlignment = Alignment.Top) {
                        Checkbox(t.done, { Graph.scope.launch { if (Sends.action("task.set", taskParams(workspace, t.short), buildJsonObject { put("done", !t.done) })) task.reload() } },
                            Modifier.padding(end = 4.dp).semantics { contentDescription = if (t.done) "Reopen" else "Done" })
                        MarkdownTitle(t.title, Modifier.weight(1f).padding(top = 12.dp), done = t.done)
                    }
                    Text(
                        listOfNotNull(t.short, if (t.done && t.done_at != null) "Done ${ago(t.done_at)}" else "Added ${ago(t.created_at)}").joinToString(" · "),
                        fontSize = Type.small, color = c.ink3,
                    )
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Label("Notes")
                        if (t.notes.isBlank()) Muted("No notes. Edit adds some.") else Markdown(t.notes)
                    }
                }
                TaskLinks(workspace, t, task.reload)
            }
        }
    }
}

@Composable
private fun Label(text: String, modifier: Modifier = Modifier) {
    Text(text.uppercase(), modifier.semantics { heading() }, fontSize = Type.tiny, fontWeight = FontWeight.SemiBold, color = LocalLp.current.ink3, letterSpacing = 0.6.sp)
}

/** Edit mode: title and notes fields, Save and Cancel. A notes save names the notes it started from; when someone else
 * changed them meanwhile, Home refuses it and the choice is theirs or mine (the web's editor). */
@Composable
private fun TaskEditor(workspace: String, t: Task, onClose: () -> Unit) {
    val c = LocalLp.current
    var title by rememberSaveable(t.id) { mutableStateOf(t.title) }
    var notes by rememberSaveable(t.id) { mutableStateOf(t.notes) }
    var base by rememberSaveable(t.id) { mutableStateOf(t.notes) }
    val startTitle by rememberSaveable(t.id) { mutableStateOf(t.title) }
    var theirs by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    val titleChanged = title.trim().isNotEmpty() && title.trim() != startTitle
    val notesChanged = notes.trimEnd() != base.trimEnd()
    fun save() {
        busy = true
        Graph.scope.launch {
            try {
                Graph.home.runAction("task.set", taskParams(workspace, t.short), buildJsonObject {
                    if (titleChanged) put("title", title.trim())
                    if (notesChanged) { put("notes", notes); put("notes_base", base) }
                })
                onClose()
            } catch (e: HomeException) {
                if (e.message?.contains("changed meanwhile") == true) {
                    theirs = runCatching { Graph.home.get("/api/tasks/${enc(workspace)}/${enc(t.short)}", Task.serializer()).notes }.getOrNull()
                    if (theirs == null) Graph.toast(e.message ?: "Home did not answer")
                } else Graph.toast(if (e.uncertain) "No answer from Home: check before trying again" else e.message ?: "Home did not answer")
            } finally { busy = false }
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Label("Title")
        OutlinedTextField(title, { title = it }, Modifier.fillMaxWidth().semantics { contentDescription = "Title" }, singleLine = true)
        Label("Notes · Markdown")
        OutlinedTextField(notes, { notes = it }, Modifier.fillMaxWidth().heightIn(min = 160.dp).semantics { contentDescription = "Notes" }, placeholder = { Text("Anything worth remembering") })
        theirs?.let { other ->
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text("Someone else changed these notes meanwhile.", fontSize = Type.small, color = c.attn)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    SmallButton(null, "Use theirs") { notes = other; base = other; theirs = null }
                    SmallButton(null, "Keep mine") { base = other; theirs = null }
                }
            }
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
            SmallButton(null, "Cancel") { onClose() }
            SmallButton("pencil", "Save", filled = true, enabled = !busy && theirs == null && title.isNotBlank() && (titleChanged || notesChanged)) { save() }
        }
    }
}

/** Links: the list (tap opens, × removes) and + that reveals the field; adding or Cancel hides it again. */
@Composable
private fun TaskLinks(workspace: String, t: Task, reload: () -> Unit) {
    val context = LocalContext.current
    var adding by rememberSaveable(t.id) { mutableStateOf(false) }
    var link by rememberSaveable(t.id) { mutableStateOf("") }
    fun cancel() { adding = false; link = "" }
    fun add() {
        val v = link.trim()
        if (v.isEmpty()) return
        Graph.scope.launch { if (Sends.action("task.link-add", taskParams(workspace, t.short), buildJsonObject { put("url", v) })) { cancel(); reload() } }
    }
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Label("Links" + if (t.links.isNotEmpty()) " · ${t.links.size}" else "", Modifier.weight(1f))
            if (!adding) IconAction("plus", "Add link", { adding = true })
        }
        if (t.links.isEmpty() && !adding) Muted("No links.")
        for (l in t.links) {
            val label = taskLinkLabel(l.url)
            val opens = l.url.startsWith("lp:") || Regex("^https?://").containsMatchIn(l.url)
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                LpIcon("link", size = 12.dp)
                Text(
                    label, Modifier.weight(1f).padding(start = 8.dp).let { if (opens) it.clickable(role = Role.Button) { Links.open(context, l.url) } else it }.padding(vertical = 12.dp),
                    fontSize = Type.body, color = if (opens) LocalLp.current.tealInk else LocalLp.current.ink, maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
                IconAction("x", "Remove $label", {
                    Graph.scope.launch { if (Sends.action("task.link-rm", taskParams(workspace, t.short), buildJsonObject { put("url", l.url) })) reload() }
                })
            }
        }
        if (adding) Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            OutlinedTextField(
                link, { link = it }, Modifier.weight(1f).semantics { contentDescription = "Link to add" }, singleLine = true,
                placeholder = { Text("URL, owner/repo#12 or lp: ID") },
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { add() }),
            )
            SmallButton(null, "Add", enabled = link.isNotBlank()) { add() }
            IconAction("x", "Cancel", { cancel() })
        }
    }
}

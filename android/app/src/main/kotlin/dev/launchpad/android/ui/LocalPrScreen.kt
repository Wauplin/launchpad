package dev.launchpad.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.launchpad.android.Graph
import dev.launchpad.android.data.AGENT_RUNNING
import dev.launchpad.android.data.DiffFile
import dev.launchpad.android.data.DiffKind
import dev.launchpad.android.data.LocalPrDetail
import dev.launchpad.android.data.LpJson
import dev.launchpad.android.data.PATCH_LIMIT
import dev.launchpad.android.data.localPrStateLabel
import dev.launchpad.android.data.localPrStatus
import dev.launchpad.android.data.mergeConsequence
import dev.launchpad.android.data.parsePatch
import dev.launchpad.android.data.publishConsequence
import dev.launchpad.android.data.publishedText
import dev.launchpad.android.gen.Note
import dev.launchpad.android.gen.Predraft
import dev.launchpad.android.net.HomeException
import kotlinx.coroutines.launch
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.net.URLEncoder

private fun enc(s: String) = URLEncoder.encode(s, "UTF-8").replace("+", "%20")

/**
 * A Local PR (web/src/features/predrafts/PredraftView.tsx, its phone layout): title and "Local PR · {state}", the
 * branch, Open agent and Refresh; Description · Changes · Commits; the banners of its state; and, while it is open,
 * Publish (a GitHub folder) or Merge with the rest in ⋯. Publish, Merge, Link, Discard, Unlock and Publish all are the
 * owner's taps with the web's confirmations. Edits and notes stay on this phone until saved or sent (the web keeps
 * them on Home).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun LocalPrScreen(route: Route.LocalPr) {
    val c = LocalLp.current
    val context = LocalContext.current
    val id = route.id
    val workspace by Graph.repo.workspaceId.collectAsStateWithLifecycle()
    val projects by Graph.repo.projects.collectAsStateWithLifecycle()
    val webPage = "/predrafts/${enc(id)}?ws=${enc(workspace)}"

    // The detail is read live (no saved copy: diffs can be large), again when the bus touches predrafts.
    var detail by remember(id) { mutableStateOf<LocalPrDetail?>(null) }
    var loadError by remember(id) { mutableStateOf<String?>(null) }
    var nonce by remember(id) { mutableIntStateOf(0) }
    val tick by Graph.repo.ticks.collectAsStateWithLifecycle()
    val touched = tick["predrafts"] ?: 0
    DisposableEffect(id) { val stop = Graph.stream.watch("predrafts"); onDispose { stop() } }
    LaunchedEffect(id, nonce, touched) {
        try { detail = Graph.home.get("/api/predrafts/${enc(id)}", LocalPrDetail.serializer()); loadError = null } catch (e: HomeException) { loadError = e.message }
    }
    val reload: () -> Unit = { nonce++ }

    var tab by rememberSaveable(id) { mutableStateOf("description") }
    var busy by remember { mutableStateOf(false) }
    var error by remember(id) { mutableStateOf<String?>(null) }
    var confirm by remember { mutableStateOf<Confirm?>(null) }
    var menu by remember { mutableStateOf(false) }
    var publishing by remember { mutableStateOf(false) }
    var linking by remember { mutableStateOf(false) }
    // Edits and notes, from the record once loaded.
    var loaded by remember(id) { mutableStateOf(false) }
    var editing by remember(id) { mutableStateOf(false) }
    var title by remember(id) { mutableStateOf("") }
    var body by remember(id) { mutableStateOf("") }
    var notes by remember(id) { mutableStateOf(listOf<Note>()) }
    var note by remember(id) { mutableStateOf("") }
    var remote by remember(id) { mutableStateOf("") }
    var draft by remember(id) { mutableStateOf(true) }
    var fork by remember(id) { mutableStateOf(false) }
    var noting by remember { mutableStateOf<Note?>(null) }
    val d = detail
    LaunchedEffect(d?.predraft?.id) {
        val p = d?.predraft ?: return@LaunchedEffect
        if (loaded) return@LaunchedEffect
        title = p.title; body = p.body; notes = p.notes
        remote = p.remote_branch ?: d.default_remote_branch
        fork = p.push_repo != null
        loaded = true
    }

    val p = d?.predraft
    if (d == null || p == null) {
        Column(Modifier.fillMaxSize().background(c.paper)) {
            ScreenBar(route.title.ifBlank { "Local PR" }, onBack = { Graph.nav.back() })
            if (loadError != null) Banner("Could not load the Local PR: $loadError", "Retry") { reload() } else Muted("Loading the Local PR…", Modifier.padding(16.dp))
        }
        return
    }
    val running = d.status in AGENT_RUNNING
    if (d.project_missing) { Orphan(p, running, reload); return }

    val status = localPrStatus(p)
    val active = status == "open"
    val state = localPrStateLabel(p, d.status)
    val github = projects.firstOrNull { it.id == p.project_id }?.gh_repo != null
    val head = d.head
    val all = if (note.isNotBlank()) notes + Note(text = note.trim()) else notes
    val canSend = !busy && !running && p.session_id != null && all.isNotEmpty()

    fun run(what: String, done: String?, block: suspend () -> Unit, after: () -> Unit = {}) {
        busy = true; error = null
        Graph.scope.launch {
            error = ownerWrite(what, block)
            if (error == null) { done?.let { Graph.toast(it) }; after() }
            busy = false
            reload()
        }
    }
    // Saves the title, description (while editing) and the notes, like the web's `save` before Publish and Send.
    val save: suspend () -> Unit = {
        Graph.home.write("PATCH", "/api/predrafts/${enc(id)}", buildJsonObject {
            if (editing) { put("title", title); put("body", body) }
            put("notes", LpJson.encodeToJsonElement(ListSerializer(Note.serializer()), all))
        })
        notes = all; note = ""; editing = false
    }
    val publish = {
        publishing = false
        confirm = Confirm(publishConsequence(head, remote, fork, draft), "Push and create PR") {
            run("GitHub", "Local PR published", {
                save()
                Graph.home.runAction("local-pr.publish", mapOf("id" to id), buildJsonObject { put("remote_branch", remote); put("draft", draft); put("head", head ?: ""); put("fork", fork) })
            })
        }
    }
    val merge = {
        confirm = Confirm(mergeConsequence(p.base_branch), "Merge into ${p.base_branch}") {
            run("${p.base_branch} on the folder's remote", "Merged into ${p.base_branch}", { Graph.home.runAction("local-pr.merge", mapOf("id" to id), buildJsonObject { put("head", head ?: "") }) })
        }
    }
    val discard = {
        confirm = Confirm("Deletes the branch on Home. Its tip stays restorable from the folder page for 30 days.", "Discard") {
            run("the Local PR", null, { Graph.home.runAction("local-pr.discard", mapOf("id" to id)) }) {
                Snacks.undo.tryEmit(UndoSnack("Local PR discarded") { dev.launchpad.android.data.Sends.action("local-pr.reopen", mapOf("id" to id), done = "Local PR reopened") })
            }
        }
    }
    val blocked = busy || running || head == null

    Column(Modifier.fillMaxSize().background(c.paper)) {
        ScreenBar(p.title, onBack = { Graph.nav.back() }) {
            p.session_id?.let { s -> TextButton(onClick = { Graph.nav.open(Links.sessionRoute(s, p.title)) }) { Text("Open agent", fontSize = Type.small) } }
            IconAction("refresh", "Refresh", {
                if (!busy) {
                    busy = true; error = null
                    Graph.scope.launch {
                        try { detail = LpJson.decodeFromJsonElement(LocalPrDetail.serializer(), Graph.home.write("POST", "/api/predrafts/${enc(id)}/refresh")) } catch (e: HomeException) { error = e.message }
                        busy = false
                    }
                }
            })
        }
        LazyColumn(Modifier.weight(1f).fillMaxWidth(), contentPadding = PaddingValues(bottom = 24.dp)) {
            item {
                Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        LpIcon("pr-local", size = 14.dp, color = c.tealInk)
                        Text("Local PR · $state", fontSize = Type.small, fontWeight = FontWeight.SemiBold, color = stateColor(status, d.status))
                    }
                    Text("${p.branch} → ${p.base_branch}", fontSize = Type.small, fontFamily = FontFamily.Monospace, color = c.ink3)
                }
                Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 2.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    for ((key, label) in listOf("description" to "Description", "files" to "Changes", "commits" to "Commits")) {
                        val n = when (key) { "files" -> d.files.size; "commits" -> d.commits.size; else -> 0 }
                        FilterChip(selected = tab == key, onClick = { tab = key }, label = {
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) { Text(label, fontSize = Type.small); CountPill(n) }
                        }, modifier = Modifier.heightIn(min = 40.dp))
                    }
                }
                HorizontalDivider(color = c.line2)
            }
            // The banners of its state, in the web's order.
            item {
                Column(Modifier.fillMaxWidth()) {
                    p.published_url?.let { url ->
                        BannerBox(c.paper) {
                            Text(publishedText(p) + if (p.merged != null) "" else " Review and merge it on its page.", fontSize = Type.small, color = c.ink3)
                            SmallButton("ext", "Open on GitHub") { Links.open(context, url) }
                            val g = d.github
                            if (p.merged == null && g != null && g.behind) Text("Not on GitHub yet: ${g.head?.take(8) ?: ""} is on Home only." + (g.error?.let { " Home's last push failed: $it" } ?: " Home is pushing it.") + " Refresh retries the push.", fontSize = Type.small, color = c.attn)
                        }
                    }
                    p.merged?.let { m ->
                        BannerBox(c.paper) {
                            Text(if (m.github) "Merged into ${p.base_branch} on GitHub ${ago(m.at)} (${m.head.take(8)})." else "Merged into ${p.base_branch} on Home at ${m.head.take(8)}.", fontSize = Type.small, color = c.ink2)
                        }
                    }
                    d.github_error?.let { BannerBox(c.attnSoft) { AttnLine(it) } }
                    if (active && d.base_ahead > 0) BannerBox(c.attnSoft) { AttnLine("Base moved: ${p.base_branch} is ${d.base_ahead.toInt()} commits ahead of this branch. Review against the refreshed base before publishing.") }
                    if (d.change_set.isNotEmpty()) BannerBox(c.paper) {
                        Text("Change set:", fontSize = Type.small, color = c.ink3)
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            for (m in d.change_set) SmallButton("pr-local", "${m.folder} · ${m.title}" + if (m.published_url != null) " · published" else if (m.merged) " · merged" else "") { Graph.nav.open(Route.LocalPr(m.id, m.title)) }
                        }
                        if (active) {
                            val open = d.change_set.count { it.published_url == null && !it.merged }
                            SmallButton("pr", "Publish all", enabled = !busy) {
                                confirm = Confirm("Publishes this Local PR and the $open other open one${if (open == 1) "" else "s"} of the set, each with its default remote branch, and links the pull requests to each other.", "Publish all") {
                                    run("GitHub", "Change set published", {
                                        save()
                                        // Each Local PR at the commit this page showed: Home publishes nothing if a branch moved since.
                                        val heads = buildJsonObject {
                                            put(id, head ?: "")
                                            for (m in d.change_set) if (m.head != null && m.published_url == null && !m.merged) put(m.id, m.head)
                                        }
                                        Graph.home.runAction("local-pr.publish-set", mapOf("id" to id), buildJsonObject { put("draft", draft); put("heads", heads) })
                                    })
                                }
                            }
                        }
                    }
                    p.remote_sync_note?.let { BannerBox(c.paper) { Text(it, fontSize = Type.small, color = c.ink2) } }
                    val pushed = p.pushed_head
                    if (active && pushed != null) BannerBox(c.attnSoft) {
                        AttnLine("Publication of ${pushed.take(8)}" + (p.remote_branch?.let { " to ${p.push_repo ?: "origin"}:$it" } ?: "") + " did not finish. Retry Publish, or unlock it.")
                        SmallButton(null, "Unlock", enabled = !busy) {
                            confirm = Confirm("Agents can change the branch again. A branch already pushed keeps its name, and the next Publish updates it. Nothing is deleted on GitHub.", "Unlock") {
                                run("the Local PR", "Local PR unlocked", { Graph.home.write("POST", "/api/predrafts/${enc(id)}/unlock") })
                            }
                        }
                    }
                    if (error != null) Box(Modifier.padding(horizontal = 16.dp, vertical = 6.dp)) { ErrorLine(error) }
                    if (all.isNotEmpty() && tab != "description") BannerBox(c.attnSoft) {
                        Text("${all.size} note${if (all.size == 1) "" else "s"} for the agent", fontSize = Type.small, fontWeight = FontWeight.SemiBold, color = c.attn)
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            SmallButton(null, "Edit notes") { tab = "description" }
                            SmallButton(null, "Send to agent", filled = true, enabled = canSend) { run("the agent", "Notes sent to the agent", { save(); Graph.home.write("POST", "/api/predrafts/${enc(id)}/feedback"); notes = emptyList() }) }
                        }
                    }
                }
            }
            when (tab) {
                "files" -> when {
                    p.archived -> item { EmptyState("info", "This Local PR was discarded.") }
                    head == null -> item { EmptyState("info", "No commits to compare yet.") }
                    d.files.isEmpty() -> item { EmptyState("info", "No changes.") }
                    else -> items(d.files, key = { "f:" + it.filename }) { f ->
                        FileDiff(f, webPage, onLine = if (active) { line, side -> noting = Note(path = f.filename, line = line.toDouble(), side = side) } else null)
                    }
                }
                "commits" -> if (d.commits.isEmpty()) item { EmptyState("commit", "No commits yet.") } else items(d.commits) { line ->
                    Text(line, Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp), fontSize = Type.small, fontFamily = FontFamily.Monospace, color = c.ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    HorizontalDivider(color = c.line2)
                }
                else -> item {
                    Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                        if (editing && active) {
                            OutlinedTextField(title, { title = it }, Modifier.fillMaxWidth(), label = { Text("PR title") }, singleLine = true, enabled = !busy)
                            OutlinedTextField(body, { body = it }, Modifier.fillMaxWidth().heightIn(min = 180.dp), label = { Text("PR description") }, enabled = !busy)
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                SmallButton(null, "Save title and description", filled = true, enabled = !busy) { run("the Local PR", "Title and description saved", { save() }) }
                                SmallButton(null, "Cancel", enabled = !busy) { title = p.title; body = p.body; editing = false }
                            }
                        } else {
                            Markdown(p.body.ifBlank { "No description yet. The agent can set it with launchpad pr update." })
                            if (active) SmallButton("pencil", "Edit title and description") { title = p.title; body = p.body; editing = true }
                        }
                        if (active) NotesSection(notes, note, busy, canSend, all.size, p.session_id != null, onNotes = { notes = it }, onNote = { note = it }) {
                            run("the agent", "Notes sent to the agent", { save(); Graph.home.write("POST", "/api/predrafts/${enc(id)}/feedback"); notes = emptyList() })
                        }
                        LocalSuggestions(id)
                    }
                }
            }
        }
        // While open: one button by state (Publish for a GitHub folder, else Merge), the rest in ⋯.
        if (active) {
            HorizontalDivider(color = c.line)
            Row(Modifier.fillMaxWidth().navigationBarsPadding().padding(12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                val filled = all.isEmpty()
                if (github) {
                    if (filled) Button(onClick = { publishing = true }, enabled = !blocked, modifier = Modifier.weight(1f).heightIn(min = 48.dp)) { Text("Publish") }
                    else OutlinedButton(onClick = { publishing = true }, enabled = !blocked, modifier = Modifier.weight(1f).heightIn(min = 48.dp)) { Text("Publish") }
                } else OutlinedButton(onClick = merge, enabled = !blocked, modifier = Modifier.weight(1f).heightIn(min = 48.dp)) { Text("Merge") }
                Box {
                    GlyphButton("⋯", "Local PR actions", { menu = true })
                    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                        if (github) {
                            DropdownMenuItem(text = { Text("Merge") }, enabled = !blocked, onClick = { menu = false; merge() })
                            DropdownMenuItem(text = { Text("Link existing pull request") }, enabled = !busy && !running && head != null, onClick = { menu = false; linking = true })
                        }
                        DropdownMenuItem(text = { Text("Discard") }, enabled = !busy && !running, onClick = { menu = false; discard() })
                        DropdownMenuItem(text = { Text("Open in the browser ↗") }, onClick = { menu = false; openInBrowser(context, webPage) })
                    }
                }
            }
        }
    }

    if (publishing) AlertDialog(
        onDismissRequest = { publishing = false },
        title = { Text("Publish on GitHub") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                OutlinedTextField(remote, { remote = it }, Modifier.fillMaxWidth(), label = { Text("Remote branch name") }, singleLine = true)
                LocalPrCheck("As a GitHub draft", draft, true) { draft = it }
                LocalPrCheck("From my fork", fork, p.pushed_head == null) { fork = it }
                Muted("From my fork: push to your fork of origin and open the PR from it, when you cannot push to origin.")
            }
        },
        confirmButton = { Button(onClick = publish, enabled = !blocked && remote.isNotBlank()) { Text("Publish") } },
        dismissButton = { TextButton(onClick = { publishing = false }) { Text("Cancel") } },
    )
    if (linking) {
        var pr by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { linking = false },
            title = { Text("Link existing pull request") },
            text = { OutlinedTextField(pr, { pr = it }, Modifier.fillMaxWidth(), placeholder = { Text("Existing pull request: number or URL") }, singleLine = true) },
            confirmButton = {
                Button(onClick = {
                    val value = pr.trim()
                    linking = false
                    confirm = Confirm("Home reads this pull request on GitHub and links it when it is in this folder's repository, targets the same base branch and its head is ${head?.take(8) ?: ""}. Nothing is pushed or posted.", "Link") {
                        run("the pull request on GitHub", "Pull request linked", { Graph.home.runAction("local-pr.link-pr", mapOf("id" to id), buildJsonObject { put("pr", value); put("head", head ?: "") }) })
                    }
                }, enabled = pr.isNotBlank() && head != null && !busy && !running) { Text("Link existing pull request") }
            },
            dismissButton = { TextButton(onClick = { linking = false }) { Text("Cancel") } },
        )
    }
    noting?.let { n ->
        var text by remember(n) { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { noting = null },
            title = { Text("Note for the agent") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("${n.path}:${n.line?.toInt()} (${if (n.side == "old") "removed" else "new"} line)", fontSize = Type.small, fontFamily = FontFamily.Monospace, color = c.ink3)
                    OutlinedTextField(text, { text = it }, Modifier.fillMaxWidth().heightIn(min = 96.dp), placeholder = { Text("What should the agent change here?") })
                }
            },
            confirmButton = { Button(onClick = { notes = notes + n.copy(text = text.trim()); noting = null }, enabled = text.isNotBlank()) { Text("Add note") } },
            dismissButton = { TextButton(onClick = { noting = null }) { Text("Cancel") } },
        )
    }
    ConfirmDialog(confirm) { confirm = null }
}

@Composable
private fun stateColor(status: String, agent: String?): Color {
    val c = LocalLp.current
    return when {
        status == "discarded" -> c.ink3
        status == "merged" || status == "published" -> c.ok
        agent in AGENT_RUNNING -> c.work
        agent == "waiting" -> c.tealInk
        agent == "error" || agent == "interrupted" -> c.danger
        else -> c.ink2
    }
}

@Composable
private fun BannerBox(background: Color, content: @Composable () -> Unit) {
    val c = LocalLp.current
    Column(Modifier.fillMaxWidth().background(background).padding(horizontal = 16.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) { content() }
    HorizontalDivider(color = c.line2)
}

@Composable
private fun LocalPrCheck(label: String, checked: Boolean, enabled: Boolean, onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = 44.dp).clickable(enabled = enabled, role = Role.Checkbox) { onChange(!checked) }, verticalAlignment = Alignment.CenterVertically) {
        Checkbox(checked = checked, onCheckedChange = null, enabled = enabled)
        Text(label, Modifier.padding(start = 8.dp), fontSize = Type.body)
    }
}

/** Notes for the agent (PredraftView's section): line notes from Changes, a general note, and Send. */
@Composable
private fun NotesSection(notes: List<Note>, note: String, busy: Boolean, canSend: Boolean, count: Int, hasAgent: Boolean, onNotes: (List<Note>) -> Unit, onNote: (String) -> Unit, onSend: () -> Unit) {
    val c = LocalLp.current
    Column(Modifier.fillMaxWidth().background(c.chrome, androidx.compose.foundation.shape.RoundedCornerShape(10.dp)).padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("NOTES FOR THE AGENT", fontSize = Type.tiny, fontWeight = FontWeight.SemiBold, color = c.ink3)
        if (notes.isEmpty()) Muted("Tap a line in Changes to add a line note, or write a general note below.")
        notes.forEachIndexed { i, n ->
            Text((n.path ?: "General") + (n.line?.let { ":${it.toInt()} (${if (n.side == "old") "removed" else "new"} line)" } ?: ""), fontSize = Type.small, fontFamily = FontFamily.Monospace, color = c.ink3)
            Row(verticalAlignment = Alignment.Top) {
                OutlinedTextField(n.text, { v -> onNotes(notes.mapIndexed { j, x -> if (j == i) x.copy(text = v) else x }) }, Modifier.weight(1f), enabled = !busy)
                IconAction("trash", "Remove note", { onNotes(notes.filterIndexed { j, _ -> j != i }) })
            }
        }
        OutlinedTextField(note, onNote, Modifier.fillMaxWidth().heightIn(min = 72.dp), placeholder = { Text("General note for the agent…") }, enabled = !busy)
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            SmallButton(null, "Send ${if (count > 0) "$count " else ""}note${if (count == 1) "" else "s"} to agent", filled = count > 0, enabled = canSend, onClick = onSend)
            Muted(if (hasAgent) "Notes stay on Home." else "No agent works on this Local PR.")
        }
    }
}

private val STATUS_LETTER = mapOf("added" to "A", "removed" to "D", "modified" to "M", "renamed" to "R", "copied" to "C")

/** A changed file: its name and +/- counts; a tap shows its diff. `onLine`: a tap on a line adds a note there. */
@Composable
private fun FileDiff(f: DiffFile, webPage: String, onLine: ((Int, String) -> Unit)?) {
    val c = LocalLp.current
    val context = LocalContext.current
    var open by rememberSaveable(f.filename) { mutableStateOf(false) }
    Column {
        Row(
            Modifier.fillMaxWidth().clickable(role = Role.Button) { open = !open }.heightIn(min = 48.dp).padding(horizontal = 12.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            LpIcon("chev", Modifier.rotate(if (open) 0f else -90f), size = 12.dp)
            Text(STATUS_LETTER[f.status] ?: f.status.take(1).uppercase(), Modifier.width(14.dp), fontSize = Type.small, fontFamily = FontFamily.Monospace, color = c.ink3)
            Text((f.previous_filename?.takeIf { it != f.filename }?.let { "$it → " } ?: "") + f.filename, Modifier.weight(1f), fontSize = Type.small, fontFamily = FontFamily.Monospace, color = c.ink, maxLines = 3, overflow = TextOverflow.Ellipsis)
            f.additions?.let { Text("+${it.toInt()}", fontSize = Type.small, color = c.ok) }
            f.deletions?.let { Text("−${it.toInt()}", fontSize = Type.small, color = c.danger) }
        }
        if (open) {
            val patch = f.patch
            when {
                patch.isNullOrEmpty() -> Muted("Binary file or patch unavailable. Open the full file to inspect it.", Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
                patch.length > PATCH_LIMIT -> Text("Patch too large: open in the browser ↗", Modifier.fillMaxWidth().clickable(role = Role.Button) { openInBrowser(context, webPage) }.padding(horizontal = 16.dp, vertical = 12.dp), fontSize = Type.small, color = c.tealInk)
                else -> PatchView(patch, onLine)
            }
        }
        HorizontalDivider(color = c.line2)
    }
}

/** A unified diff: numbers, then the line in monospace on its color; long lines scroll sideways together. */
@Composable
private fun PatchView(patch: String, onLine: ((Int, String) -> Unit)?) {
    val c = LocalLp.current
    val lines = remember(patch) { parsePatch(patch) }
    val add = if (c.dark) Color(0xFF12361F) else Color(0xFFE6F6EA)
    val del = if (c.dark) Color(0xFF3D1A1D) else Color(0xFFFCE8EA)
    Box(Modifier.fillMaxWidth().background(c.sunk).horizontalScroll(rememberScrollState())) {
        Column(Modifier.width(IntrinsicSize.Max).widthIn(min = 360.dp)) {
            for (l in lines) {
                val bg = when (l.kind) { DiffKind.Add -> add; DiffKind.Del -> del; DiffKind.Hunk -> c.workSoft; else -> Color.Transparent }
                val number = l.new ?: l.old
                val tap = if (onLine != null && number != null && l.kind != DiffKind.Hunk) Modifier.clickable { onLine(number, if (l.kind == DiffKind.Del) "old" else "new") } else Modifier
                Row(Modifier.fillMaxWidth().background(bg).then(tap)) {
                    Text(l.old?.toString() ?: "", Modifier.width(36.dp).padding(end = 4.dp), fontSize = Type.tiny, fontFamily = FontFamily.Monospace, color = c.ink3, maxLines = 1)
                    Text(l.new?.toString() ?: "", Modifier.width(36.dp).padding(end = 4.dp), fontSize = Type.tiny, fontFamily = FontFamily.Monospace, color = c.ink3, maxLines = 1)
                    val sign = when (l.kind) { DiffKind.Add -> "+"; DiffKind.Del -> "-"; DiffKind.Context -> " "; else -> "" }
                    Text(sign + l.text, Modifier.padding(end = 12.dp), fontSize = Type.small, fontFamily = FontFamily.Monospace, color = if (l.kind == DiffKind.Hunk || l.kind == DiffKind.Meta) c.ink3 else c.ink, softWrap = false, maxLines = 1)
                }
            }
        }
    }
}

/** The folder of this Local PR was removed from Launchpad: the record and Discard only (PredraftView `Orphan`). */
@Composable
private fun Orphan(p: Predraft, running: Boolean, reload: () -> Unit) {
    val c = LocalLp.current
    val context = LocalContext.current
    var error by remember { mutableStateOf<String?>(null) }
    var confirm by remember { mutableStateOf<Confirm?>(null) }
    val active = !p.archived && p.published_url == null && p.merged == null
    Column(Modifier.fillMaxSize().background(c.paper)) {
        ScreenBar(p.title, onBack = { Graph.nav.back() })
        Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            StateChip("Local PR · folder removed", c.attn)
            Text(p.title, fontSize = Type.big, fontWeight = FontWeight.SemiBold, color = c.ink)
            Text("${p.branch} → ${p.base_branch}", fontSize = Type.small, fontFamily = FontFamily.Monospace, color = c.ink3)
            Text("The folder of this Local PR is no longer registered in Launchpad, so its commits and changes cannot be reviewed or published from here. " + when {
                active -> "Discard archives this record."
                p.archived -> "This Local PR was discarded."
                p.merged != null -> "This Local PR was merged."
                else -> "This Local PR was published."
            }, fontSize = Type.body, color = c.ink2)
            p.published_url?.let { url -> SmallButton("ext", "Published on GitHub as #${p.published_number?.toInt() ?: ""}") { Links.open(context, url) } }
            if (p.body.isNotBlank()) Markdown(p.body)
            p.remote_sync_note?.let { Text(it, fontSize = Type.small, color = c.ink2) }
            ErrorLine(error)
            if (active) {
                SmallButton(null, "Discard", enabled = !running) {
                    confirm = Confirm("Archives the record.", "Discard") {
                        Graph.scope.launch { error = ownerWrite("the Local PR") { Graph.home.write("POST", "/api/predrafts/${enc(p.id)}/discard") }; reload() }
                    }
                }
                if (running) Muted("An agent is still working on this branch.")
            }
        }
    }
    ConfirmDialog(confirm) { confirm = null }
}

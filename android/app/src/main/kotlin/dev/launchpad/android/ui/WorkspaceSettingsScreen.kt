package dev.launchpad.android.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.launchpad.android.Graph
import dev.launchpad.android.data.plural
import kotlinx.coroutines.launch
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * Settings → Workspace (web/src/features/settings/WorkspaceSettings.tsx): the name (saves on Done or when the field
 * loses focus), its folders, its bots, and Delete. Tools and MCP servers of the workspace stay in the browser: they
 * are granted in Credentials and tools.
 */
@Composable
fun WorkspaceSettingsScreen() {
    val c = LocalLp.current
    val context = LocalContext.current
    val focus = LocalFocusManager.current
    val repo = Graph.repo
    val workspaceId by repo.workspaceId.collectAsStateWithLifecycle()
    val workspaces by repo.workspaces.collectAsStateWithLifecycle()
    val projects by repo.projects.collectAsStateWithLifecycle()
    val allBots by repo.bots.collectAsStateWithLifecycle()
    val threads by repo.threads.collectAsStateWithLifecycle()
    val w = workspaces.firstOrNull { it.id == workspaceId }
    val bots = allBots.filter { it.workspace_id == workspaceId }.sortedBy { it.created_at }
    val folders = projects.count { it.workspace_id == workspaceId && !it.is_temp }
    val last = workspaces.size <= 1
    val save = remember(workspaceId) { SaveState() }
    var name by remember(workspaceId, w?.name) { mutableStateOf(w?.name ?: "") }
    var focused by remember { mutableStateOf(false) }
    fun commit() {
        val n = name.trim()
        if (w == null || n.isEmpty() || n == w.name) return
        Graph.scope.launch {
            if (save.run { Graph.home.runAction("workspace.rename", mapOf("id" to w.id), buildJsonObject { put("name", n) }) }) repo.invalidate("workspaces")
        }
    }
    Page("Workspace", actions = { BrowserGlyph("/settings/workspace") }) {
        if (w == null) { item { Muted("Loading the workspace…", Modifier.padding(16.dp)) }; return@Page }
        item { Muted("${w.name} · ${plural(folders, "folder")} · ${plural(bots.size, "bot")}", Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp)) }
        item {
            SettingsSection("Name") {
                OutlinedTextField(
                    name, { name = it },
                    Modifier.fillMaxWidth().onFocusChanged { f -> if (focused && !f.isFocused) commit(); focused = f.isFocused },
                    label = { Text("Workspace name") }, singleLine = true,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { focus.clearFocus(); commit() }),
                )
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Muted("Names the window and the workspace menu.", Modifier.weight(1f))
                    SaveMark(save)
                }
            }
        }
        item {
            SettingsSection("Folders") {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(plural(folders, "folder"), Modifier.weight(1f), fontSize = Type.body, color = c.ink)
                    SmallButton(null, "Open Folders") { Graph.nav.open(Route.Folders) }
                }
                Muted("Every folder belongs to one workspace.")
            }
        }
        item {
            SettingsSection("Bots", end = { SmallButton("plus", "New bot ↗") { openInBrowser(context, "/chats?new=true&ws=${android.net.Uri.encode(w.id)}") } }) {
                if (bots.isEmpty()) Muted("No bot in ${w.name}.")
            }
        }
        items(bots.size) { i ->
            val b = bots[i]
            val bName = b.settings.name.ifBlank { b.slug }
            PlaceRow("comment", bName, if (b.paused) "Paused" else null) {
                // The bot's latest chat, else a new chat (the phone website opens the bot's chats).
                val t = threads.filter { it.bot_id == b.id && it.archived_at == null }.maxByOrNull { it.created_at }
                Graph.nav.open(if (t != null) Route.Conversation(b.id, t.id, t.title.ifBlank { bName }) else Route.NewChat())
            }
        }
        item {
            SettingsSection("Tools and MCP servers", end = { BrowserGlyph("/settings/workspace") }) {
                Muted("Sessions of ${w.name} can use the tools and MCP servers granted to it in Credentials and tools. Their tokens stay on Home. Which of them new sessions get by default is set in the browser.")
            }
        }
        item {
            SettingsSection("Delete") {
                if (last) Text("The last workspace cannot be deleted: Launchpad always shows one.", fontSize = Type.body, color = c.ink2)
                else Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("Delete this workspace", fontSize = Type.body, color = c.ink)
                    Muted("Only an empty workspace can be deleted: move or remove its folders first.")
                    ConfirmButton("Delete workspace", "Deletes ${w.name} and its bots. This window then shows another workspace.", confirmLabel = "Delete ${w.name}", icon = "trash") {
                        Graph.scope.launch {
                            val done = settingsWrite { Graph.home.runAction("workspace.delete", mapOf("id" to w.id)) }
                            if (done != null) {
                                // Like the web: the window shows another workspace.
                                workspaces.firstOrNull { it.id != w.id }?.let { repo.switchWorkspace(it.id) }
                                repo.invalidate("workspaces", "bots")
                                Graph.nav.back()
                            }
                        }
                    }
                }
            }
        }
    }
    LaunchedEffect(workspaceId) { save.state = "idle" }
}

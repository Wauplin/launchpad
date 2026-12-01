package dev.launchpad.android.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.launchpad.android.Graph
import dev.launchpad.android.data.inWorkspace
import dev.launchpad.android.data.isBot
import dev.launchpad.android.data.isRunning
import dev.launchpad.android.data.todayOf
import dev.launchpad.android.gen.TodayItem
import dev.launchpad.android.net.Conn
import kotlinx.coroutines.launch
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** The section title of a tab's root (the web's `pageTitle`). */
private fun titleOf(tab: Tab) = tab.label

/** Today's items of a workspace that belong to its chats: a bot's question or answer, a channel that asks you (`useChatsNeedCount`). */
fun chatsNeed(items: List<TodayItem>, isBotSession: (String) -> Boolean): Int =
    items.count { it.kind == "channel_ask" || (it.kind in listOf("question", "finished", "failed") && it.session_id?.let(isBotSession) == true) }

/**
 * The phone shell (web/src/mobile/MobileShell.tsx): a section bar with the workspace sheet, the section title and the
 * status (a detail page replaces it with its own bar), one page at a time, and the bottom tabs Today · Chats · Agents
 * · More with their counts. The tabs hide while the keyboard is up.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun Shell() {
    val c = LocalLp.current
    val nav = Graph.nav
    val repo = Graph.repo
    val workspace by repo.workspaceId.collectAsStateWithLifecycle()
    val workspaces by repo.workspaces.collectAsStateWithLifecycle()
    val today by repo.today.collectAsStateWithLifecycle()
    val sessions by repo.sessions.collectAsStateWithLifecycle()
    val projects by repo.projects.collectAsStateWithLifecycle()
    val conn by Graph.stream.conn.collectAsStateWithLifecycle()

    val here = remember(today, workspace) { todayOf(today, workspace) }
    val bySession = remember(sessions) { sessions.associateBy { it.id } }
    val chats = remember(here, bySession) { chatsNeed(here) { id -> bySession[id]?.isBot == true } }
    val running = remember(sessions, projects, workspace) { sessions.count { it.isRunning && inWorkspace(it, workspace, projects) } }
    val more = here.count { it.kind == "routine" }
    val elsewhere = remember(today, workspaces, workspace) { workspaces.filter { it.id != workspace }.sumOf { todayOf(today, it.id).size } }

    BackHandler(enabled = nav.stack.isNotEmpty() || nav.tab != Tab.Today || nav.goTo || nav.workspaces) { nav.back() }
    val top = nav.top
    val keyboard = WindowInsets.isImeVisible

    Column(Modifier.fillMaxSize().background(c.paper)) {
        if (top == null) SectionBar(
            workspaces.firstOrNull { it.id == workspace }?.name ?: "Launchpad", elsewhere, titleOf(nav.tab),
        ) { TabEnd(nav.tab) }
        if (top == null) ConnectionBar(conn)
        var content = Modifier.weight(1f).fillMaxWidth()
        if (top == null) content = content.consumeWindowInsets(WindowInsets.statusBars)
        if (!keyboard) content = content.consumeWindowInsets(WindowInsets.navigationBars)
        Box(content) {
            when (top) {
                null -> when (nav.tab) {
                    Tab.Today -> TodayScreen()
                    Tab.Chats -> ChatsScreen()
                    Tab.Agents -> AgentsScreen()
                    Tab.More -> MoreScreen()
                }
                is Route.Conversation -> ConversationScreen(top)
                is Route.ChannelChat -> ChannelScreen(top)
                is Route.NewChat -> NewChatScreen(top)
                is Route.Agent -> AgentScreen(top)
                is Route.Composer -> LaunchComposer(top)
                Route.Folios -> FoliosScreen()
                is Route.FolioReader -> FolioScreen(top)
                Route.Schedules -> SchedulesScreen()
                Route.Folders -> FoldersScreen()
                is Route.Folder -> FolderScreen(top)
                is Route.Files -> FilesScreen(top)
                Route.Tasks -> TasksScreen()
                is Route.Task -> TaskScreen(top)
                Route.Topics -> TopicsScreen()
                is Route.Topic -> TopicScreen(top)
                Route.Knowledge -> KnowledgeScreen()
                is Route.KnowledgeNote -> KnowledgeNoteScreen(top)
                Route.Terminals -> TerminalsScreen()
                is Route.Terminal -> TerminalScreen(top)
                Route.Settings -> SettingsScreen()
                Route.Setup -> SetupScreen()
                Route.ThisPhone -> ThisPhoneScreen()
                is Route.LocalPr -> LocalPrScreen(top)
                Route.WorkspaceSettings -> WorkspaceSettingsScreen()
                Route.Presets -> PresetsScreen()
                Route.Runners -> RunnersScreen()
                Route.Usage -> UsageScreen()
                Route.Profiles -> ProfilesScreen()
                Route.Connections -> ConnectionsScreen()
                is Route.Browser -> HandoffScreen(top)
            }
        }
        if (!keyboard) TabBar(nav.tab, here.size, chats, running, more)
    }
    if (nav.workspaces) WorkspaceSheet { nav.workspaces = false }
    if (nav.goTo) GoToDialog { nav.goTo = false }
}

/** A tab root's primary button (the web's `PhoneBarEnd`): New chat on Chats, New agent on Agents. */
@Composable
private fun RowScope.TabEnd(tab: Tab) {
    when (tab) {
        Tab.Chats -> SmallButton("plus", "New chat") { Graph.nav.open(Route.NewChat()) }
        Tab.Agents -> SmallButton("plus", "New agent") { Graph.nav.open(Route.Composer()) }
        else -> {}
    }
}

/** The web's `btn btn-sm`: an outlined button with an icon. */
@Composable
fun SmallButton(icon: String?, label: String, filled: Boolean = false, enabled: Boolean = true, onClick: () -> Unit) {
    val content: @Composable RowScope.() -> Unit = {
        if (icon != null) LpIcon(icon, size = 12.dp, color = if (filled) androidx.compose.ui.graphics.Color.White else LocalLp.current.ink2)
        if (icon != null) androidx.compose.foundation.layout.Spacer(Modifier.size(4.dp))
        Text(label, fontSize = Type.small, maxLines = 1)
    }
    val pad = androidx.compose.foundation.layout.PaddingValues(horizontal = 10.dp, vertical = 0.dp)
    if (filled) Button(onClick = onClick, enabled = enabled, modifier = Modifier.heightIn(min = 36.dp), contentPadding = pad, shape = RoundedCornerShape(8.dp), content = content)
    else OutlinedButton(onClick = onClick, enabled = enabled, modifier = Modifier.heightIn(min = 36.dp), contentPadding = pad, shape = RoundedCornerShape(8.dp), content = content)
}

/** The section bar: the workspace (with what waits in the others), the section title centered, the page's end and the status. */
@Composable
private fun SectionBar(workspace: String, elsewhere: Int, title: String, end: @Composable RowScope.() -> Unit) {
    val c = LocalLp.current
    Column(Modifier.background(c.chrome).statusBarsPadding()) {
        Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Row(
                Modifier.weight(1f).clip(RoundedCornerShape(8.dp))
                    .clickable(role = Role.Button) { Graph.nav.workspaces = true }
                    .heightIn(min = 44.dp).padding(horizontal = 8.dp)
                    .semantics { contentDescription = "Workspace: $workspace. Change workspace" + if (elsewhere > 0) " ($elsewhere waiting)" else "" },
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(workspace, Modifier.weight(1f, fill = false), fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                LpIcon("chev", size = 14.dp)
                CountPill(elsewhere, needs = true)
            }
            Text(title, Modifier.widthIn(max = 160.dp).semantics { heading() }, fontSize = Type.title, fontWeight = FontWeight.Bold, color = c.ink, textAlign = TextAlign.Center, maxLines = 1)
            Row(Modifier.weight(1f), horizontalArrangement = Arrangement.End, verticalAlignment = Alignment.CenterVertically) {
                end()
                StatusButton(warningsOnly = false)
            }
        }
        HorizontalDivider(color = c.line)
    }
}

/** The bottom tabs with their counts; a tap replaces the pages above the tab (Back returns to Today). */
@Composable
private fun TabBar(current: Tab, today: Int, chats: Int, running: Int, more: Int) {
    val c = LocalLp.current
    Column(Modifier.background(c.chrome).navigationBarsPadding()) {
        HorizontalDivider(color = c.line)
        Row(Modifier.fillMaxWidth()) {
            for (t in Tab.entries) {
                val (icon, count, needs) = when (t) {
                    Tab.Today -> Triple("okcircle", today, true)
                    Tab.Chats -> Triple("comment", chats, true)
                    Tab.Agents -> Triple("agents", running, false)
                    Tab.More -> Triple("more", more, true)
                }
                val on = t == current
                val color = if (on) c.tealInk else c.ink3
                Box(
                    Modifier.weight(1f).heightIn(min = 54.dp).clickable(role = Role.Tab) { Graph.nav.select(t) }
                        .semantics { selected = on; contentDescription = t.label + if (count > 0) ", $count" else "" },
                    contentAlignment = Alignment.Center,
                ) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        LpIcon(icon, size = 20.dp, color = color)
                        Text(t.label, fontSize = Type.tiny, color = color, fontWeight = if (on) FontWeight.SemiBold else FontWeight.Normal)
                    }
                    CountPill(count, needs, Modifier.align(Alignment.TopCenter).offset(x = 16.dp, y = 6.dp))
                }
            }
        }
    }
}

/**
 * The status (web/src/mobile/ServerStatus.tsx): a dot that is teal when live; a tap tells the state and retries.
 * `warningsOnly`: shown only while something needs a look (a detail page's bar).
 */
@Composable
fun StatusButton(warningsOnly: Boolean) {
    val c = LocalLp.current
    val conn by Graph.stream.conn.collectAsStateWithLifecycle()
    val stale by Graph.repo.stale.collectAsStateWithLifecycle()
    var open by remember { mutableStateOf(false) }
    val (color, state) = when (conn) {
        Conn.Live -> (if (stale) c.attn else c.tealInk) to (if (stale) "Live · refreshing" else "Live")
        Conn.Connecting, Conn.Paused -> c.line to "Connecting"
        Conn.Updating -> c.attn to "Home is updating"
        Conn.Starting -> c.attn to "Home is starting"
        Conn.AuthExpired -> c.danger to "Sign in again"
        is Conn.Incompatible -> c.danger to "Update needed"
        is Conn.Offline -> c.attn to "Offline"
    }
    if (warningsOnly && (conn == Conn.Live || conn == Conn.Connecting || conn == Conn.Paused)) return
    Box {
        Box(
            Modifier.size(44.dp).clip(RoundedCornerShape(22.dp)).clickable(role = Role.Button) { open = true }.semantics { contentDescription = "Connection: $state" },
            contentAlignment = Alignment.Center,
        ) { Dot(color) }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp).widthIn(min = 220.dp, max = 300.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(state, fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink)
                Text(Graph.store.link.value.space, fontSize = Type.small, color = c.ink3)
                val last by Graph.stream.lastData.collectAsStateWithLifecycle()
                last?.let { Text("Last data ${ago(it.toDouble())}", fontSize = Type.small, color = c.ink3) }
                TextButton(onClick = { open = false; Graph.stream.retryNow(); Graph.scope.launch { Graph.repo.refresh() } }) { Text("Refresh now") }
            }
        }
    }
}

/** The state of the link when it is not Live, under the section bar. */
@Composable
fun ConnectionBar(conn: Conn) {
    val context = LocalContext.current
    val last by Graph.stream.lastData.collectAsStateWithLifecycle()
    when (conn) {
        is Conn.Offline -> Banner("Offline · showing saved data" + ((conn.lastData ?: last)?.let { " from ${ago(it.toDouble())}" } ?: ""), "Retry now") { Graph.stream.retryNow() }
        Conn.Starting -> Banner("Home is starting (the Space wakes up). Retrying…", "Retry now") { Graph.stream.retryNow() }
        Conn.Updating -> Banner("Home is updating · writes wait until it is back")
        Conn.AuthExpired -> Banner("Hugging Face no longer accepts the login.", "Sign in again") { Graph.signIn.start(context, reauth = true) }
        is Conn.Incompatible -> Banner(conn.message, "Check again") { Graph.stream.retryNow() }
        Conn.Live, Conn.Connecting, Conn.Paused -> {}
    }
}

/** The workspace sheet (web/src/mobile/WorkspaceSheet.tsx): each workspace with what waits there, and New workspace. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun WorkspaceSheet(onClose: () -> Unit) {
    val c = LocalLp.current
    val repo = Graph.repo
    val workspace by repo.workspaceId.collectAsStateWithLifecycle()
    val workspaces by repo.workspaces.collectAsStateWithLifecycle()
    val today by repo.today.collectAsStateWithLifecycle()
    var creating by remember { mutableStateOf(false) }
    var name by remember { mutableStateOf("") }
    ModalBottomSheet(onDismissRequest = onClose, containerColor = c.paper) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 16.dp)) {
            Text("Workspaces", Modifier.padding(horizontal = 16.dp, vertical = 8.dp).semantics { heading() }, fontSize = Type.title, fontWeight = FontWeight.SemiBold, color = c.ink)
            HorizontalDivider(color = c.line2)
            for (w in workspaces) {
                val on = w.id == workspace
                val n = if (on) 0 else todayOf(today, w.id).size
                Column {
                    Row(
                        Modifier.fillMaxWidth().clickable(role = Role.Button) { Graph.scope.launch { repo.switchWorkspace(w.id) }; onClose() }.heightIn(min = 48.dp).padding(horizontal = 16.dp)
                            .semantics { selected = on },
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Box(Modifier.size(28.dp).clip(RoundedCornerShape(6.dp)).background(if (on) c.teal else c.sunk), contentAlignment = Alignment.Center) {
                            Text(w.name.trim().take(1).uppercase(), fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = if (on) androidx.compose.ui.graphics.Color.White else c.ink2)
                        }
                        Text(w.name, Modifier.weight(1f), fontSize = Type.title, color = if (on) c.tealInk else c.ink, fontWeight = if (on) FontWeight.SemiBold else FontWeight.Normal, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        if (n > 0) CountPill(n, needs = true, Modifier.semantics { contentDescription = "$n waiting" })
                        if (on) LpIcon("check", size = 16.dp, color = c.tealInk)
                    }
                    HorizontalDivider(color = c.line2)
                }
            }
            if (creating) Row(Modifier.fillMaxWidth().padding(16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(name, { name = it }, Modifier.weight(1f), placeholder = { Text("Workspace name") }, singleLine = true)
                Button(onClick = {
                    val n = name.trim()
                    Graph.scope.launch {
                        val r = runCatching { Graph.home.runAction("workspace.create", input = buildJsonObject { put("name", n) }) }
                        r.onSuccess { json ->
                            repo.invalidate("workspaces")
                            (json as? kotlinx.serialization.json.JsonObject)?.get("id")?.let { id -> (id as? kotlinx.serialization.json.JsonPrimitive)?.content?.let { repo.switchWorkspace(it) } }
                            onClose()
                        }.onFailure { Graph.toast(it.message ?: "Not created") }
                    }
                }, enabled = name.isNotBlank()) { Text("Create") }
            } else Row(
                Modifier.fillMaxWidth().clickable(role = Role.Button) { creating = true }.heightIn(min = 48.dp).padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Box(Modifier.size(28.dp), contentAlignment = Alignment.Center) { LpIcon("plus", size = 14.dp, color = c.tealInk) }
                Text("New workspace", fontSize = Type.title, color = c.tealInk)
            }
        }
    }
}

/** More → Go to a link or ID (web/src/app/GoTo.tsx): a pasted `lp:` ID or Home link opens its page. */
@Composable
private fun GoToDialog(onClose: () -> Unit) {
    val context = LocalContext.current
    var text by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text("Go to a link or ID") },
        text = {
            OutlinedTextField(text, { text = it }, Modifier.fillMaxWidth(), placeholder = { Text("lp:chat/… or https://…") }, singleLine = true)
        },
        confirmButton = {
            Button(onClick = {
                val t = text.trim()
                onClose()
                Graph.scope.launch { Links.openResolved(context, t, fromOutside = false) }
            }, enabled = text.isNotBlank()) { Text("Open") }
        },
        dismissButton = { TextButton(onClick = onClose) { Text("Cancel") } },
    )
}

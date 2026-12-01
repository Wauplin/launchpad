package dev.launchpad.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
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
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import kotlinx.serialization.builtins.serializer
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.launchpad.android.Graph
import dev.launchpad.android.data.CHAT_SECTIONS
import dev.launchpad.android.data.ConversationKind
import dev.launchpad.android.data.ConversationRow
import dev.launchpad.android.data.GROUPS
import dev.launchpad.android.data.SendState
import dev.launchpad.android.data.Sends
import dev.launchpad.android.data.agentRow
import dev.launchpad.android.data.agents
import dev.launchpad.android.data.chats
import dev.launchpad.android.data.groupOf
import dev.launchpad.android.data.inWorkspace
import dev.launchpad.android.data.isBot
import dev.launchpad.android.data.thread
import dev.launchpad.android.data.titleOf
import dev.launchpad.android.gen.Session
import dev.launchpad.android.gen.Topic
import dev.launchpad.android.data.LpJson
import dev.launchpad.android.data.searchText
import androidx.compose.material3.Checkbox
import androidx.compose.foundation.layout.Box
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.coroutines.launch
import kotlinx.serialization.builtins.ListSerializer

/** Where a row leads. */
fun routeOf(row: ConversationRow): Route = when (row.kind) {
    ConversationKind.Chat -> Route.Conversation(row.botId ?: "", row.thread ?: "main", row.title)
    ConversationKind.Channel -> Route.ChannelChat(row.channelId ?: "", row.title)
    ConversationKind.Agent -> Route.Agent(row.sessionId ?: "", row.title)
}

/** The page of a Today item: its agent or chat, its channel, else Today with its card open. */
fun routeOf(item: dev.launchpad.android.gen.TodayItem, sessions: List<Session>): Route? {
    val session = item.session_id?.let { id -> sessions.firstOrNull { it.id == id } }
    return when {
        item.kind == "channel_ask" -> Route.ChannelChat(item.record, item.title)
        item.kind == "local_pr" -> Route.LocalPr(item.record, item.title)
        session != null && session.isBot -> Route.Conversation(session.launch_spec.bot?.id ?: "", session.thread, item.title)
        item.session_id != null -> Route.Agent(item.session_id, item.title)
        else -> null
    }
}

private fun glyph(kind: ConversationKind) = when (kind) {
    ConversationKind.Chat -> "comment"
    ConversationKind.Channel -> "tag"
    ConversationKind.Agent -> "agents"
}

/** A row of Chats or Agents: icon, title, one line, and the state at the end in its color. */
@Composable
fun ConversationListRow(row: ConversationRow, onClick: () -> Unit = { Graph.nav.open(routeOf(row)) }) {
    val c = LocalLp.current
    Column {
        Row(
            Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onClick).heightIn(min = 56.dp).padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            LpIcon(glyph(row.kind), color = toneColor(row.tone).takeIf { row.tone != dev.launchpad.android.data.Tone.Idle } ?: c.ink3)
            Column(Modifier.weight(1f)) {
                Text(row.title, fontSize = Type.body, fontWeight = FontWeight.Medium, color = c.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (row.line.isNotBlank()) Text(row.line, fontSize = Type.small, color = c.ink3, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Column(horizontalAlignment = Alignment.End) {
                if (row.label.isNotBlank()) Text(row.label, fontSize = Type.tiny, color = if (row.tone == dev.launchpad.android.data.Tone.Idle) c.ink3 else toneColor(row.tone), fontWeight = FontWeight.SemiBold, maxLines = 1)
                if (row.last > 0) Text(ago(row.last), fontSize = Type.tiny, color = c.ink3, maxLines = 1)
            }
        }
        HorizontalDivider(color = c.line2)
    }
}

/** A collapsible group heading of a list (the web's `Group`). */
@Composable
fun GroupHeading(title: String, count: Int, highlight: Boolean = false, collapsed: Boolean = false, onToggle: (() -> Unit)? = null) {
    val c = LocalLp.current
    Column(Modifier.background(c.paper)) {
        Row(
            Modifier.fillMaxWidth().let { if (onToggle != null) it.clickable(role = Role.Button, onClick = onToggle) else it }.heightIn(min = 36.dp).padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            if (onToggle != null) LpIcon("chev", Modifier.rotate(if (collapsed) -90f else 0f), size = 12.dp)
            Text(title.uppercase(), Modifier.semantics { heading() }, fontSize = Type.tiny, fontWeight = FontWeight.SemiBold, color = if (highlight) c.attn else c.ink3, letterSpacing = 0.6.sp)
            CountPill(count, needs = highlight)
        }
        HorizontalDivider(color = c.line2)
    }
}

/**
 * Chats (web/src/features/chats/ChatsView.tsx): the chats with the workspace's bots and its channels and DMs, by
 * state (Needs you first), newest first in each; New chat in the bar.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChatsScreen() {
    val repo = Graph.repo
    val workspace by repo.workspaceId.collectAsStateWithLifecycle()
    val bots by repo.bots.collectAsStateWithLifecycle()
    val threads by repo.threads.collectAsStateWithLifecycle()
    val sessions by repo.sessions.collectAsStateWithLifecycle()
    val channels by repo.channels.collectAsStateWithLifecycle()
    val refreshing by repo.refreshing.collectAsStateWithLifecycle()
    val loaded by repo.loaded.collectAsStateWithLifecycle()
    val all = remember(workspace, bots, threads, sessions, channels) { chats(workspace, bots, threads, sessions, channels) }
    var collapsed by rememberSaveable { mutableStateOf(setOf<String>()) }
    // Search (web/src/features/chats/ChatList.tsx): titles, lines and participants here, message text on Home.
    var search by rememberSaveable { mutableStateOf<String?>(null) }
    val q = search?.trim().orEmpty()
    val found = rememberMessageSearch(workspace, q)
    val rows = remember(all, q, found) {
        if (q.isEmpty()) all else all.filter { r ->
            q.lowercase() in r.searchText() || r.sessionIds.any { it in found.sessions } || (r.channelId != null && r.channelId in found.channels)
        }
    }
    val c = LocalLp.current
    Column(Modifier.fillMaxSize()) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
        FilterChip(selected = search != null, onClick = { search = if (search == null) "" else null }, label = { LpIcon("search", size = 14.dp) }, modifier = Modifier.heightIn(min = 40.dp).semantics { contentDescription = "Search chats and messages" })
    }
    if (search != null) OutlinedTextField(search ?: "", { search = it }, Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp), placeholder = { Text("Search chats and messages…") }, singleLine = true)
    if (q.isNotEmpty() && found.searching) Muted("Searching messages…", Modifier.padding(horizontal = 16.dp))
    HorizontalDivider(color = c.line2)
    PullToRefreshBox(isRefreshing = refreshing && loaded, onRefresh = { Graph.stream.retryNow(); Graph.scope.launch { repo.refresh() } }, modifier = Modifier.weight(1f)) {
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp)) {
            if (!loaded) item { Muted("Loading chats…", Modifier.padding(16.dp)) }
            else if (rows.isEmpty() && q.isNotEmpty()) item {
                Column {
                    EmptyState("search", "No chat matches.")
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center) { SmallButton(null, "Clear search") { search = null } }
                }
            }
            else if (rows.isEmpty()) item {
                Column {
                    EmptyState("comment", "No chat in this workspace yet.")
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center) { SmallButton("plus", "New chat") { Graph.nav.open(Route.NewChat()) } }
                }
            }
            for (section in CHAT_SECTIONS) {
                val list = rows.filter { it.section == section }
                if (list.isEmpty()) continue
                // While searching, every match shows, collapsed sections included.
                val closed = section in collapsed && q.isEmpty()
                item(key = "s:$section") { GroupHeading(section, list.size, highlight = section == "Needs you", collapsed = closed) { collapsed = if (section in collapsed) collapsed - section else collapsed + section } }
                if (!closed) items(list, key = { it.key }) { ConversationListRow(it) }
            }
        }
    }
    }
}

/** What Home's message search found: sessions (`/api/sessions/search`) and channels (`/api/chat-search`). */
data class MessageMatches(val sessions: Set<String> = emptySet(), val channels: Set<String> = emptySet(), val searching: Boolean = false)

/** The message search of a query, 250 ms after the last keystroke; nothing while the query is empty. */
@Composable
fun rememberMessageSearch(workspace: String, q: String, channels: Boolean = true): MessageMatches {
    var found by remember { mutableStateOf(MessageMatches()) }
    LaunchedEffect(workspace, q) {
        if (q.isEmpty()) { found = MessageMatches(); return@LaunchedEffect }
        found = found.copy(searching = true)
        kotlinx.coroutines.delay(250)
        val e = java.net.URLEncoder.encode(q, "UTF-8")
        val ids = ListSerializer(String.serializer())
        val sessions = runCatching { Graph.home.get("/api/sessions/search?q=$e", ids) }.getOrDefault(emptyList())
        val chans = if (channels) runCatching { Graph.home.get("/api/chat-search?workspace=${java.net.URLEncoder.encode(workspace, "UTF-8")}&q=$e", ids) }.getOrDefault(emptyList()) else emptyList()
        found = MessageMatches(sessions.toSet(), chans.toSet(), false)
    }
    return found
}

/** Chats → New chat: a bot of the workspace, then the first message, which starts its thread. */
@Composable
fun NewChatScreen(route: Route.NewChat) {
    val c = LocalLp.current
    val repo = Graph.repo
    val workspace by repo.workspaceId.collectAsStateWithLifecycle()
    val bots by repo.bots.collectAsStateWithLifecycle()
    val mine = remember(bots, workspace) { bots.filter { it.workspace_id == workspace }.sortedBy { it.created_at } }
    var picked by rememberSaveable(route.botId) { mutableStateOf(route.botId) }
    val bot = mine.firstOrNull { it.id == picked }
    Column(Modifier.fillMaxSize().background(c.paper)) {
        ScreenBar(if (bot == null) "New chat" else "New chat with ${bot.settings.name.ifBlank { bot.slug }}", onBack = { if (picked != null && route.botId == null) picked = null else Graph.nav.back() })
        if (bot == null) {
            LazyColumn(Modifier.weight(1f)) {
                if (mine.isEmpty()) item { EmptyState("comment", "No bot in this workspace.") }
                items(mine, key = { it.id }) { b ->
                    PlaceRow("comment", b.settings.name.ifBlank { b.slug }, if (b.paused) "Paused" else null) { picked = b.id }
                }
            }
        } else {
            val name = bot.settings.name.ifBlank { bot.slug }
            val send: suspend (String, List<dev.launchpad.android.gen.FileAttachment>) -> Boolean = { text, files ->
                val o = Sends.deliver(Sends.botMessage(bot.id, null, text, files))
                val thread = Sends.receipt(o)?.thread
                when (o.state) {
                    SendState.Sent -> {
                        repo.invalidate("threads", "sessions")
                        Graph.nav.replace(Route.Conversation(bot.id, thread?.takeIf { it.isNotEmpty() } ?: "main", name))
                        true
                    }
                    SendState.Uncertain -> { Graph.toast("No answer from Home: check the bot's chats before sending again"); true }
                    else -> { Graph.toast("Not sent: ${o.error ?: "no connection"}"); false }
                }
            }
            Column(Modifier.weight(1f).padding(16.dp)) {
                Muted("Your first message starts a new thread with $name.")
                Starters(bot.settings.starters ?: emptyList()) { s -> Graph.scope.launch { send(s, emptyList()) } }
            }
            Composer("new:${bot.id}", "Message $name…", onSend = send)
        }
    }
}

/**
 * Agents (web/src/features/agents/AgentsView.tsx): search, the topic filter and the groups Needs you · Running · …
 * · Archived (more on demand); New agent in the bar opens the composer.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AgentsScreen() {
    val c = LocalLp.current
    val repo = Graph.repo
    val workspace by repo.workspaceId.collectAsStateWithLifecycle()
    val sessions by repo.sessions.collectAsStateWithLifecycle()
    val projects by repo.projects.collectAsStateWithLifecycle()
    val refreshing by repo.refreshing.collectAsStateWithLifecycle()
    val loaded by repo.loaded.collectAsStateWithLifecycle()
    var search by rememberSaveable { mutableStateOf<String?>(null) }
    var topic by rememberSaveable { mutableStateOf<String?>(null) }
    var topicMenu by remember { mutableStateOf(false) }
    var archivedLimit by remember { mutableIntStateOf(30) }
    var collapsed by rememberSaveable { mutableStateOf(setOf("archived")) }
    var topics by remember(workspace) { mutableStateOf(Graph.cache.read("topics-$workspace", ListSerializer(Topic.serializer())) ?: emptyList()) }
    LaunchedEffect(workspace) {
        runCatching { Graph.home.get("/api/topics?workspace=" + java.net.URLEncoder.encode(workspace, "UTF-8"), ListSerializer(Topic.serializer())) }
            .onSuccess { topics = it; Graph.cache.write("topics-$workspace", ListSerializer(Topic.serializer()), it) }
    }
    val inTopic = topics.firstOrNull { it.id == topic }?.session_ids?.toSet()
    val q = search?.trim()?.lowercase().orEmpty()
    val found = rememberMessageSearch(workspace, q, channels = false)
    fun keep(s: Session) = (inTopic == null || s.id in inTopic) && (q.isEmpty() || titleOf(s).lowercase().contains(q) || s.prompt.lowercase().contains(q) || (s.last_message ?: "").lowercase().contains(q) || s.id in found.sessions)
    // Select sessions to add them to a topic (the web's selection mode; adding is the owner's tap).
    var selecting by rememberSaveable { mutableStateOf(false) }
    var selected by rememberSaveable { mutableStateOf(setOf<String>()) }
    var picking by remember { mutableStateOf(false) }
    val live = remember(workspace, sessions, projects, topic, q, topics, found) { agents(workspace, sessions, projects).filter(::keep) }
    val archived = remember(workspace, sessions, projects, topic, q, topics, found) {
        sessions.filter { !it.isBot && it.status == "closed" && inWorkspace(it, workspace, projects) && keep(it) }.sortedByDescending { it.status_since }
    }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            FilterChip(selected = search != null, onClick = { search = if (search == null) "" else null }, label = { LpIcon("search", size = 14.dp) }, modifier = Modifier.heightIn(min = 40.dp))
            androidx.compose.foundation.layout.Box {
                FilterChip(selected = topic != null, onClick = { topicMenu = true }, label = {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        LpIcon("tag", size = 14.dp); Text(topics.firstOrNull { it.id == topic }?.name ?: "Topic", fontSize = Type.small)
                    }
                }, modifier = Modifier.heightIn(min = 40.dp))
                DropdownMenu(expanded = topicMenu, onDismissRequest = { topicMenu = false }) {
                    DropdownMenuItem(text = { Text("Every agent") }, onClick = { topic = null; topicMenu = false })
                    for (t in topics) DropdownMenuItem(text = { Text("${t.name} · ${t.session_ids.size}") }, onClick = { topic = t.id; topicMenu = false })
                }
            }
            FilterChip(selected = selecting, onClick = { selecting = !selecting; selected = emptySet() }, label = { LpIcon("check", size = 14.dp) }, modifier = Modifier.heightIn(min = 40.dp).semantics { contentDescription = "Select sessions" })
        }
        if (search != null) OutlinedTextField(search ?: "", { search = it }, Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp), placeholder = { Text("Search agents…") }, singleLine = true)
        if (q.isNotEmpty() && found.searching) Muted("Searching messages…", Modifier.padding(horizontal = 16.dp))
        if (selecting) Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(if (selected.isEmpty()) "Tick sessions to add them to a topic" else "${selected.size} selected", Modifier.weight(1f), fontSize = Type.small, color = c.ink2)
            if (selected.isNotEmpty()) SmallButton("tag", "Add to topic…", filled = true) { picking = true }
        }
        if (picking) TopicPickerSheet(workspace, topics, onClose = { picking = false }) { t ->
            picking = false
            Graph.scope.launch {
                try {
                    val target = t ?: return@launch
                    Graph.home.runAction("topic.members", mapOf("id" to target.id), buildJsonObject { put("session_ids", JsonArray(selected.map { JsonPrimitive(it) })); put("present", true) })
                    Graph.toast("Added ${selected.size} to ${target.name}")
                    selecting = false; selected = emptySet()
                    runCatching { Graph.home.get("/api/topics?workspace=" + java.net.URLEncoder.encode(workspace, "UTF-8"), ListSerializer(Topic.serializer())) }.onSuccess { topics = it }
                } catch (e: dev.launchpad.android.net.HomeException) { Graph.toast(e.message ?: "Not added") }
            }
        }
        HorizontalDivider(color = c.line2)
        PullToRefreshBox(isRefreshing = refreshing && loaded, onRefresh = { Graph.stream.retryNow(); Graph.scope.launch { repo.refresh() } }, modifier = Modifier.weight(1f)) {
            LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp)) {
                if (!loaded) item { Muted("Loading agents…", Modifier.padding(16.dp)) }
                else if (live.isEmpty() && archived.isEmpty()) item {
                    Column {
                        EmptyState("agents", if (q.isNotEmpty() || topic != null) "No agent matches." else "No agent in this workspace yet.")
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center) { SmallButton("plus", "New agent") { Graph.nav.open(Route.Composer()) } }
                    }
                }
                val grouped = live.groupBy(::groupOf)
                for ((group, title) in GROUPS + ("archived" to "Archived")) {
                    val rows = if (group == "archived") archived else grouped[group] ?: continue
                    if (rows.isEmpty()) continue
                    val closed = group in collapsed
                    item(key = "g:$group") { GroupHeading(title, rows.size, highlight = group == "needs_you", collapsed = closed) { collapsed = if (closed) collapsed - group else collapsed + group } }
                    if (closed) continue
                    val shown = if (group == "archived") rows.take(archivedLimit) else rows
                    items(shown, key = { it.id }) { s ->
                        if (selecting) Row(verticalAlignment = Alignment.CenterVertically) {
                            Checkbox(s.id in selected, { selected = if (s.id in selected) selected - s.id else selected + s.id })
                            Box(Modifier.weight(1f)) { ConversationListRow(agentRow(s)) { selected = if (s.id in selected) selected - s.id else selected + s.id } }
                        } else ConversationListRow(agentRow(s))
                    }
                    if (group == "archived" && rows.size > archivedLimit) item(key = "more") { TextButton(onClick = { archivedLimit += 50 }, modifier = Modifier.padding(horizontal = 4.dp)) { Text("Show more") } }
                }
            }
        }
    }
}

/**
 * Add to topic (web/src/features/topics/TopicPicker.tsx): find a topic by name, or create one with that name; the
 * answer is the topic picked (created first when new). Topic memberships are the owner's click.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TopicPickerSheet(workspace: String, topics: List<Topic>, onClose: () -> Unit, onPick: (Topic?) -> Unit) {
    var name by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    val trimmed = name.trim().take(80)
    val shown = topics.filter { it.name.contains(trimmed, ignoreCase = true) }
    val canCreate = trimmed.isNotEmpty() && topics.none { it.name.equals(trimmed, ignoreCase = true) }
    androidx.compose.material3.ModalBottomSheet(onDismissRequest = onClose) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(bottom = 24.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Add to topic", fontSize = Type.title, fontWeight = FontWeight.SemiBold)
            OutlinedTextField(name, { name = it.take(80) }, Modifier.fillMaxWidth(), placeholder = { Text("Find or create a topic…") }, singleLine = true)
            if (canCreate) PlaceRow("plus", "Create “$trimmed”", chevron = false) {
                if (busy) return@PlaceRow
                busy = true
                Graph.scope.launch {
                    try {
                        val t = LpJson.decodeFromJsonElement(Topic.serializer(), Graph.home.runAction("topic.create", input = buildJsonObject { put("workspace_id", workspace); put("name", trimmed) }))
                        onPick(t)
                    } catch (e: dev.launchpad.android.net.HomeException) { Graph.toast(e.message ?: "Not created") } finally { busy = false }
                }
            }
            for (t in shown) PlaceRow("tag", t.name, "${t.session_ids.size}", chevron = false) { onPick(t) }
            if (shown.isEmpty() && !canCreate) Muted("No topic yet: type a name to create one.")
        }
    }
}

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
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.launchpad.android.Graph
import dev.launchpad.android.data.todayOf
import dev.launchpad.android.gen.TodayItem
import kotlinx.coroutines.launch

/** Today's filters, in Home's order (web/src/features/today/data.ts `FILTERS`). */
val TODAY_FILTERS = listOf(
    "answer" to "Answer", "review" to "Review", "approve" to "Approve", "send" to "Send", "github" to "GitHub", "fix" to "Fix",
)

/** A short name of a Today item's kind, for its meta line. */
val KIND_LABEL = mapOf(
    "question" to "Question", "finished" to "Finished", "failed" to "Failed", "local_pr" to "Local PR", "proposal" to "Proposal", "outbox" to "Outbox",
    "suggestion" to "Suggestion", "routine" to "Routine", "runner" to "Runner", "home_update" to "Home update", "cli_update" to "Agent CLI update",
    "channel_ask" to "Asks you", "oracle" to "Oracle", "review_request" to "Review request",
)

private val KIND_ICON = mapOf(
    "question" to "comment", "finished" to "okcircle", "failed" to "xcircle", "local_pr" to "pr-local", "proposal" to "spark", "outbox" to "mail",
    "suggestion" to "pr", "routine" to "clock", "runner" to "term", "home_update" to "download", "cli_update" to "download", "channel_ask" to "comment", "oracle" to "eye",
)

private val EMPTY = mapOf(
    "all" to "Nothing waits for you.", "done" to "Nothing handled in the last 30 days.", "answer" to "No question waits.", "review" to "Nothing to review.",
    "approve" to "No card to approve.", "send" to "No message to send.", "github" to "Nothing to post on GitHub.", "fix" to "Nothing to fix.",
)

/**
 * Today (web/src/features/today/TodayView.tsx): chips All · Answer · Review · Approve · Send · GitHub · Fix · Done, the
 * workspace's items in Home's order with a heading before each kind of decision, one row each; a tap opens a row
 * with its buttons. A card link (`?card=`) opens and scrolls to that row.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TodayScreen() {
    val c = LocalLp.current
    val repo = Graph.repo
    val nav = Graph.nav
    val workspace by repo.workspaceId.collectAsStateWithLifecycle()
    val today by repo.today.collectAsStateWithLifecycle()
    val sessions by repo.sessions.collectAsStateWithLifecycle()
    val refreshing by repo.refreshing.collectAsStateWithLifecycle()
    val loaded by repo.loaded.collectAsStateWithLifecycle()
    var view by rememberSaveable { mutableStateOf("all") }
    var expanded by rememberSaveable { mutableStateOf(setOf<String>()) }
    val items = remember(today, workspace) { todayOf(today, workspace) }
    val done = remember(today, workspace) { today.done.filter { it.workspaces.isEmpty() || workspace in it.workspaces } }
    val card = nav.card
    val shown = when (view) { "all" -> items; "done" -> done; else -> items.filter { it.filter == view } }
    val counts = remember(items) { items.groupingBy { it.filter }.eachCount() }
    val list = rememberLazyListState()
    LaunchedEffect(card, items, done) {
        val id = card ?: return@LaunchedEffect
        view = if (items.none { it.id == id } && done.any { it.id == id }) "done" else "all"
        expanded = expanded + id
        val rows = if (view == "done") done else items
        val i = rows.indexOfFirst { it.id == id }
        // Headings come before rows under All: scroll near it.
        if (i >= 0) list.scrollToItem(i)
        // Found, or Home's fresh list does not have it (handled or gone): the link is done.
        if (i >= 0 || !repo.stale.value) nav.card = null
    }

    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Chip("All", items.size, view == "all") { view = "all" }
            for ((id, label) in TODAY_FILTERS) if ((counts[id] ?: 0) > 0 || view == id) Chip(label, counts[id] ?: 0, view == id) { view = id }
            Chip("Done", 0, view == "done") { view = "done" }
        }
        HorizontalDivider(color = c.line2)
        PullToRefreshBox(isRefreshing = refreshing && loaded, onRefresh = { Graph.stream.retryNow(); Graph.scope.launch { repo.refresh() } }, modifier = Modifier.weight(1f)) {
            LazyColumn(Modifier.fillMaxSize(), state = list, contentPadding = PaddingValues(bottom = 16.dp)) {
                if (!loaded) item { Muted("Loading Today…", Modifier.padding(16.dp)) }
                else if (shown.isEmpty()) item { EmptyState("check", EMPTY[view] ?: "") }
                var last: String? = null
                for ((index, item) in shown.withIndex()) {
                    if (view == "all" && item.filter != last) {
                        val heading = item.filter
                        item(key = "h:$heading:$index") { Heading(TODAY_FILTERS.firstOrNull { it.first == heading }?.second ?: heading, counts[heading] ?: 0) }
                        last = heading
                    }
                    item(key = item.id) {
                        if (view == "done") DoneRow(item)
                        else TodayRow(item, item.id in expanded, sessions) { expanded = if (item.id in expanded) expanded - item.id else expanded + item.id }
                    }
                }
            }
        }
    }
}

@Composable
private fun Chip(label: String, count: Int, active: Boolean, onClick: () -> Unit) {
    FilterChip(selected = active, onClick = onClick, label = {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(label, fontSize = Type.small)
            CountPill(count, needs = true)
        }
    }, modifier = Modifier.heightIn(min = 40.dp))
}

@Composable
fun Heading(text: String, count: Int? = null) {
    val c = LocalLp.current
    Column {
        Row(Modifier.fillMaxWidth().padding(start = 12.dp, end = 12.dp, top = 16.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(text.uppercase(), Modifier.semantics { heading() }, fontSize = Type.tiny, fontWeight = FontWeight.SemiBold, color = c.ink3, letterSpacing = 0.6.sp)
            if (count != null) Text(count.toString(), fontSize = Type.tiny, color = c.ink3)
        }
        HorizontalDivider(color = c.line2)
    }
}

/** The web's `Empty`: an icon and one line, in the middle of the page. */
@Composable
fun EmptyState(icon: String, text: String) {
    val c = LocalLp.current
    Column(Modifier.fillMaxWidth().padding(vertical = 48.dp, horizontal = 24.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        LpIcon(icon, size = 28.dp, color = c.ink3)
        Text(text, fontSize = Type.body, color = c.ink3)
    }
}

/** One waiting item: its icon, title and meta; a tap opens it with its detail and buttons (`ItemActions`). */
@Composable
private fun TodayRow(item: TodayItem, open: Boolean, sessions: List<dev.launchpad.android.gen.Session>, toggle: () -> Unit) {
    val c = LocalLp.current
    Column(Modifier.background(if (open) c.chrome else c.paper)) {
        Row(
            Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = toggle).heightIn(min = 60.dp).padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            LpIcon(KIND_ICON[item.kind] ?: "info", Modifier.padding(top = 2.dp), color = if (item.kind == "failed" || item.kind == "routine") c.danger else c.attn)
            Column(Modifier.weight(1f)) {
                Text(item.title, fontSize = Type.body, fontWeight = FontWeight.Medium, color = c.ink, maxLines = if (open) 6 else 2, overflow = TextOverflow.Ellipsis)
                val meta = listOfNotNull(KIND_LABEL[item.kind], item.github, ago(item.at).takeIf { it.isNotEmpty() }, item.count?.takeIf { it > 1 }?.let { "${it.toInt()} items" }).joinToString(" · ")
                Text(meta, fontSize = Type.small, color = c.ink3, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (!open && item.detail.isNotBlank()) Text(item.detail, fontSize = Type.small, color = c.ink2, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (open) Column(Modifier.fillMaxWidth().padding(start = 40.dp, end = 12.dp, bottom = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            // An Outbox message or a Suggestion shows its whole card instead (ItemActions).
            if (item.detail.isNotBlank() && item.kind != "outbox" && item.kind != "suggestion") Markdown(item.detail)
            for (g in item.grouped) Text("· ${g.title}", fontSize = Type.small, color = c.ink2)
            ItemActions(item, sessions)
        }
        HorizontalDivider(color = c.line2)
    }
}

/** A handled item of the last 30 days, with where it went. */
@Composable
private fun DoneRow(item: TodayItem) {
    val c = LocalLp.current
    Column {
        Row(Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(horizontal = 12.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            LpIcon("check", Modifier.padding(top = 2.dp), color = c.ok)
            Column(Modifier.weight(1f)) {
                Text(item.title, fontSize = Type.body, color = c.ink2, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Text(listOfNotNull(KIND_LABEL[item.kind], item.outcome, ago(item.at).takeIf { it.isNotEmpty() }).joinToString(" · "), fontSize = Type.small, color = c.ink3)
            }
        }
        HorizontalDivider(color = c.line2)
    }
}

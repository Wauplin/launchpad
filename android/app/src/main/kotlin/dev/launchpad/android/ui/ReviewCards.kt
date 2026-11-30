package dev.launchpad.android.ui

import androidx.compose.foundation.background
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.FilterChip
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.launchpad.android.Graph
import dev.launchpad.android.data.LpJson
import dev.launchpad.android.data.actionKind
import dev.launchpad.android.data.actionOptions
import dev.launchpad.android.data.commentPlace
import dev.launchpad.android.data.describeAction
import dev.launchpad.android.data.parseReviewers
import dev.launchpad.android.data.postPlan
import dev.launchpad.android.data.postedToast
import dev.launchpad.android.data.ranked
import dev.launchpad.android.data.requestReviewers
import dev.launchpad.android.data.reviewersText
import dev.launchpad.android.data.suggestionItemUrl
import dev.launchpad.android.data.targetOf
import dev.launchpad.android.gen.LineComment
import dev.launchpad.android.gen.OutboxMessage
import dev.launchpad.android.gen.Suggestion
import dev.launchpad.android.net.HomeException
import kotlinx.coroutines.launch
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.net.URLEncoder

// The cards of Today that need reading before an owner click (web/src/features/outbox/MessageCard.tsx,
// web/src/features/suggestions/Suggestions.tsx), and the helpers of every owner write on the review pages.

/**
 * Runs one owner write: null when it ran, else what to show. An uncertain answer is never repeated: the owner checks
 * `what` first.
 */
suspend fun ownerWrite(what: String, block: suspend () -> Unit): String? = try {
    block(); null
} catch (e: HomeException) {
    if (e.uncertain) "No answer from Home: check $what before trying again" else e.message ?: "Home did not answer"
}

/** A confirmation waiting for the owner's tap: the web's ConfirmButton text and its confirm label. */
data class Confirm(val text: String, val label: String, val run: () -> Unit)

/** The dialog of a [Confirm]; null shows nothing. */
@Composable
fun ConfirmDialog(confirm: Confirm?, onDismiss: () -> Unit) {
    if (confirm == null) return
    AlertDialog(
        onDismissRequest = onDismiss,
        text = { Text(confirm.text) },
        confirmButton = { Button(onClick = { onDismiss(); confirm.run() }) { Text(confirm.label) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

/** A failed write or Home's refusal, under a card or a page. */
@Composable
fun ErrorLine(text: String?) {
    if (text.isNullOrBlank()) return
    val c = LocalLp.current
    Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        LpIcon("alert", Modifier.padding(top = 2.dp), size = 12.dp, color = c.danger)
        Text(text, fontSize = Type.small, color = c.danger)
    }
}

/** An amber warning line (the web's `text-attn` paragraphs with an alert icon). */
@Composable
fun AttnLine(text: String) {
    val c = LocalLp.current
    Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        LpIcon("alert", Modifier.padding(top = 2.dp), size = 12.dp, color = c.attn)
        Text(text, fontSize = Type.small, color = c.attn)
    }
}

/** A small pill with a state word (the web's `Badge`). */
@Composable
fun StateChip(text: String, color: androidx.compose.ui.graphics.Color) {
    Text(text, Modifier.border(1.dp, color, RoundedCornerShape(9.dp)).padding(horizontal = 7.dp, vertical = 1.dp), fontSize = Type.tiny, color = color, fontWeight = FontWeight.SemiBold, maxLines = 1)
}

private fun enc(s: String) = URLEncoder.encode(s, "UTF-8").replace("+", "%20")

// ------------------------------------------------------------------------------------------------ Outbox

private val CONNECTION_KIND = mapOf("slack" to "Slack", "discord" to "Discord", "generic" to "Webhook")

/** Today's outbox row, opened: its message's card (found by `record` in `/api/outbox`). */
@Composable
fun OutboxItem(record: String) {
    val read = rememberRead("outbox", "/api/outbox", ListSerializer(OutboxMessage.serializer()), "outbox")
    val m = read.value?.firstOrNull { it.id == record }
    when {
        m != null -> OutboxCard(m, read.reload)
        read.value == null && read.error != null -> ErrorLine("Could not load the message: ${read.error}")
        read.value != null && !read.stale -> Muted("This message is no longer in the Outbox.")
        else -> Muted("Loading the message…")
    }
}

/**
 * An Outbox message (MessageCard.tsx): drafts are editable; Send, It arrived and Discard are the owner's taps with the
 * web's confirmations. A send that did not complete shows Uncertain and is never sent again.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun OutboxCard(m: OutboxMessage, reload: () -> Unit) {
    val c = LocalLp.current
    var body by remember(m.id, m.body) { mutableStateOf(m.body) }
    var title by remember(m.id, m.title) { mutableStateOf(m.title ?: "") }
    var busy by remember { mutableStateOf(false) }
    var error by remember(m.id) { mutableStateOf<String?>(null) }
    var confirm by remember { mutableStateOf<Confirm?>(null) }
    val draft = m.status == "draft"
    val edited = body != m.body || title != (m.title ?: "")
    val uncertain = m.status == "uncertain" || m.status == "sending"
    val save: suspend () -> Unit = {
        if (edited) Graph.home.write("PATCH", "/api/outbox/${enc(m.id)}", buildJsonObject { put("body", body); if (title.isNotBlank()) put("title", title.trim()) else put("title", JsonNull) })
    }
    fun run(what: String, done: String?, block: suspend () -> Unit) {
        busy = true; error = null
        Graph.scope.launch {
            error = ownerWrite(what, block)
            if (error == null && done != null) Graph.toast(done)
            busy = false
            reload()
        }
    }
    Column(
        Modifier.fillMaxWidth().background(c.paper, RoundedCornerShape(10.dp)).border(1.dp, c.line, RoundedCornerShape(10.dp)).padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp), itemVerticalAlignment = Alignment.CenterVertically) {
            LpIcon("send", size = 12.dp)
            Text(m.connection, fontSize = Type.small, fontWeight = FontWeight.SemiBold, color = c.ink2)
            Text("${CONNECTION_KIND[m.kind] ?: m.kind} · drafted by ${m.author} ${ago(m.created_at)}", fontSize = Type.small, color = c.ink3)
            if (m.status == "sent") StateChip("Sent" + (m.sent_at?.let { " ${ago(it)}" } ?: ""), c.ok)
            if (uncertain) StateChip(if (m.status == "sending") "Sending" else "Uncertain", c.attn)
            if (m.status == "discarded") StateChip("Discarded", c.ink3)
        }
        if (draft) {
            if (m.title != null || title.isNotEmpty()) OutlinedTextField(title, { title = it }, Modifier.fillMaxWidth(), enabled = !busy, label = { Text("Title") }, placeholder = { Text("Title (optional)") }, singleLine = true)
            OutlinedTextField(body, { body = it }, Modifier.fillMaxWidth().heightIn(min = 120.dp), enabled = !busy, label = { Text("Message") })
        } else {
            m.title?.takeIf { it.isNotBlank() }?.let { Text(it, fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink) }
            Text(m.body, fontSize = Type.body, color = c.ink2)
        }
        if (uncertain) AttnLine("Uncertain, check the destination: the send did not complete and may have arrived in ${m.connection}. Launchpad never sends it again.")
        if (draft) ErrorLine(m.error)
        ErrorLine(error)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            if (draft) {
                Button(onClick = {
                    confirm = Confirm("Sends this message to ${m.connection} now.", "Send now") {
                        run("${m.connection}", "Sent to ${m.connection}") { save(); Graph.home.runAction("outbox.send", mapOf("id" to m.id)) }
                    }
                }, enabled = !busy && body.isNotBlank(), modifier = Modifier.heightIn(min = 44.dp)) { Text("Send") }
                if (edited) SmallButton(null, "Save edit", enabled = !busy && body.isNotBlank()) { run("the Outbox", null) { save() } }
                if (edited) SmallButton(null, "Cancel edit", enabled = !busy) { body = m.body; title = m.title ?: "" }
            }
            if (m.status == "uncertain") SmallButton("check", "It arrived", enabled = !busy) { run("the Outbox", null) { Graph.home.write("POST", "/api/outbox/${enc(m.id)}/mark-sent") } }
            if (draft || m.status == "uncertain") SmallButton(null, "Discard", enabled = !busy) {
                val text = if (m.status == "uncertain") "Check the destination first: it may already be there." else "Moves the draft to Discarded."
                confirm = Confirm(text, "Discard") { run("the Outbox", "Message discarded") { Graph.home.runAction("outbox.discard", mapOf("id" to m.id)) } }
            }
        }
    }
    ConfirmDialog(confirm) { confirm = null }
}

// ------------------------------------------------------------------------------------------------ Suggestions

/** Today's suggestion row, opened: its card (found by `record` in `/api/suggestions`), and Open agent. */
@Composable
fun SuggestionItem(record: String) {
    val read = rememberRead("suggestions", "/api/suggestions", ListSerializer(Suggestion.serializer()), "suggestions")
    val s = read.value?.firstOrNull { it.id == record }
    when {
        s != null -> Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            SuggestionCard(s, read.reload)
            s.session_id?.let { id -> SmallButton("agents", "Open agent") { Graph.nav.open(Links.sessionRoute(id)) } }
        }
        read.value == null && read.error != null -> ErrorLine("Could not load the suggestion: ${read.error}")
        read.value != null && !read.stale -> Muted("This suggestion is no longer waiting.")
        else -> Muted("Loading the suggestion…")
    }
}

/** The suggestions of a Local PR (Suggestions.tsx `LocalSuggestions`). */
@Composable
fun LocalSuggestions(localPr: String) {
    val read = rememberRead("suggestions", "/api/suggestions", ListSerializer(Suggestion.serializer()), "suggestions")
    val list = read.value.orEmpty().filter { targetOf(it.target).localPr == localPr }
    if (list.isEmpty()) return
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("Suggestions (${list.size})", fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = LocalLp.current.ink)
        for (s in list) SuggestionCard(s, read.reload)
    }
}

/**
 * A suggested comment or review, or only actions (Suggestions.tsx `SuggestionCard`): Post sends it to GitHub in one
 * tap after the web's confirmation, then runs the ticked actions once. A Local PR's suggestion is added to its notes.
 * Edits stay on this phone until Save edit (the web keeps them on Home).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SuggestionCard(s: Suggestion, reload: () -> Unit) {
    val c = LocalLp.current
    val context = LocalContext.current
    val t = remember(s.target) { targetOf(s.target) }
    val local = t.localPr != null
    val onlyActions = s.kind == "action"
    val agentActions = remember(s.actions) { s.actions.mapNotNull { it as? JsonObject } }
    var editing by remember(s.id) { mutableStateOf(false) }
    var body by remember(s.id, s.body) { mutableStateOf(s.body) }
    var event by remember(s.id, s.event) { mutableStateOf(s.event) }
    var merge by remember(s.id, s.merge) { mutableStateOf(s.merge) }
    var runCi by remember(s.id, s.run_ci) { mutableStateOf(s.run_ci) }
    var comments by remember(s.id, s.comments) { mutableStateOf(s.comments) }
    var ticked by remember(s.id, s.actions) { mutableStateOf(agentActions) }
    var busy by remember { mutableStateOf(false) }
    var error by remember(s.id) { mutableStateOf<String?>(null) }
    var confirm by remember { mutableStateOf<Confirm?>(null) }
    val shownBody = if (editing) body else s.body
    val shownEvent = if (editing) event else s.event
    val shownComments = if (editing) comments else s.comments
    val shownMerge = if (shownEvent == "APPROVE") (if (editing) merge else s.merge) else null
    val shownRunCi = if (editing) runCi else s.run_ci
    val actions = if (local) emptyList() else ranked(ticked)
    val plan = postPlan(s.kind, shownEvent, shownComments.size, shownMerge, shownRunCi, actions, t.replyUrl != null, local)
    val itemUrl = suggestionItemUrl(s.kind, t)
    fun reset() { body = s.body; event = s.event; merge = s.merge; runCi = s.run_ci; comments = s.comments; editing = false }
    val save: suspend () -> Unit = {
        Graph.home.runAction("suggestion.edit", mapOf("id" to s.id), buildJsonObject {
            put("body", body); put("event", event)
            put("merge", shownMerge?.let { JsonPrimitive(it) } ?: JsonNull)
            put("run_ci", runCi)
            put("comments", LpJson.encodeToJsonElement(ListSerializer(LineComment.serializer()), comments))
            if (!local) put("actions", JsonArray(actions))
        })
    }
    fun run(post: Boolean) {
        busy = true; error = null
        Graph.scope.launch {
            error = ownerWrite(if (local) "the Local PR's notes" else "GitHub") {
                if (editing) save()
                if (post) Graph.home.runAction("suggestion.post", mapOf("id" to s.id), if (local) null else buildJsonObject { put("actions", JsonArray(actions)) })
            }
            if (error == null) {
                if (post) Graph.toast(postedToast(s.kind, local, plan.followup))
                editing = false
            }
            busy = false
            reload()
        }
    }
    Column(
        Modifier.fillMaxWidth().background(c.tealSoft, RoundedCornerShape(10.dp)).border(1.dp, c.teal.copy(alpha = 0.4f), RoundedCornerShape(10.dp)).padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp), itemVerticalAlignment = Alignment.CenterVertically) {
            Text("Suggestion by ${s.author}", fontSize = Type.small, fontWeight = FontWeight.SemiBold, color = c.tealInk)
            val then = if (!onlyActions && plan.followup.isNotEmpty()) ", then ${dev.launchpad.android.data.joined(plan.followup)}" else ""
            if (plan.what == null && t.replyUrl != null) {
                Text("Reply to ${t.replyAuthor?.let { "$it's" } ?: "a"} comment", Modifier.clickable(role = Role.Button) { Links.open(context, t.replyUrl) }, fontSize = Type.small, color = c.tealInk)
                if (then.isNotEmpty()) Text(then, fontSize = Type.small, color = c.ink2)
            } else Text((plan.what ?: "Comment") + then, fontSize = Type.small, color = c.ink2)
            s.head?.let { Text(it.take(7), fontSize = Type.small, fontFamily = FontFamily.Monospace, color = c.ink3) }
            when (s.status) {
                "posted" -> StateChip(if (local) "Saved to Local PR notes" else if (onlyActions) "Done" else "Posted", c.ok)
                "inserted" -> StateChip("Inserted on GitHub", c.tealInk)
                "posted_by_hand" -> StateChip("Posted by you on GitHub", c.ok)
            }
        }
        if (editing && s.status == "draft") {
            OutlinedTextField(body, { body = it }, Modifier.fillMaxWidth().heightIn(min = 140.dp), enabled = !busy, label = { Text("Suggested text") })
            if (s.kind == "review") ChipRow("Suggested review type", listOf("COMMENT" to "Comment", "APPROVE" to "Approve", "REQUEST_CHANGES" to "Request changes"), event, !busy) { event = it }
            if (s.kind == "review" && !local) {
                val choices = listOf("none" to "Nothing else", "merge" to "Merge", "run_ci" to "Run CI").filter { it.first != "merge" || event == "APPROVE" }
                val current = if (shownMerge != null) "merge" else if (runCi) "run_ci" else "none"
                ChipRow("After posting", choices, current, !busy) { id -> merge = if (id == "merge") merge ?: s.merge ?: "squash" else null; runCi = id == "run_ci" }
            }
        } else if (onlyActions) Text("No comment: only the actions below.", fontSize = Type.body, color = c.ink2)
        else Markdown(s.body)
        if (shownComments.isNotEmpty()) Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(if (shownComments.size == 1) "1 line comment" else "${shownComments.size} line comments", fontSize = Type.small, fontWeight = FontWeight.SemiBold, color = c.ink)
            shownComments.forEachIndexed { i, lc ->
                Column(Modifier.fillMaxWidth().padding(start = 8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(commentPlace(lc.path, lc.line.toLong(), lc.start_line?.toLong(), lc.side), fontSize = Type.small, fontFamily = FontFamily.Monospace, color = c.tealInk, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Markdown(lc.body)
                    if (editing && s.status == "draft") SmallButton(null, "Remove", enabled = !busy) { comments = comments.filterIndexed { j, _ -> j != i } }
                }
            }
        }
        if (s.status == "draft" && !local) ActionTicks(actionOptions(s.kind, t.github, agentActions), ticked, onlyActions, !busy) { ticked = ranked(it) }
        s.followup_error?.let { AttnLine(it) }
        if (s.status == "posting" || s.status == "uncertain") AttnLine("Publication was attempted. Check GitHub before discarding or creating another suggestion. Automatic retries are disabled.")
        ErrorLine(error)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp), itemVerticalAlignment = Alignment.CenterVertically) {
            if (s.status == "draft") {
                if (!onlyActions) SmallButton(if (editing) null else "pencil", if (editing) "Save edit" else "Edit", enabled = !busy && !(editing && body.isBlank())) { if (editing) run(false) else editing = true }
                if (editing) SmallButton(null, "Cancel edit", enabled = !busy) { reset() }
                if (local) Button(onClick = { run(true) }, enabled = !busy && shownBody.isNotBlank(), modifier = Modifier.heightIn(min = 44.dp)) { Text(if (busy) "Working…" else "Add to local notes") }
                else Button(onClick = { confirm = Confirm(plan.consequence, plan.button) { run(true) } }, enabled = !busy && (if (onlyActions) actions.isNotEmpty() else shownBody.isNotBlank()), modifier = Modifier.heightIn(min = 44.dp)) { Text(plan.button) }
                if (!local && itemUrl != null) SmallButton("ext", "Open on GitHub") { Links.open(context, itemUrl) }
                Text(if (local) "Stays in Launchpad." else "Posts to GitHub when you tap.", fontSize = Type.small, color = c.ink3)
            }
            if (s.status == "inserted") Text("In GitHub's comment box: post it there with GitHub's button.", fontSize = Type.small, color = c.ink3)
            if (s.status != "posted" && s.status != "posted_by_hand") SmallButton(null, "Discard", enabled = !busy && s.status != "posting") {
                val text = if (s.status == "posting" || s.status == "uncertain") "Check GitHub first: it may already be posted." else "Deletes the local suggestion."
                confirm = Confirm(text, "Discard") {
                    busy = true; error = null
                    Graph.scope.launch {
                        error = ownerWrite("GitHub") { Graph.home.runAction("suggestion.discard", mapOf("id" to s.id)) }
                        if (error == null) Graph.toast("Suggestion discarded")
                        busy = false; reload()
                    }
                }
            }
            s.url?.let { url -> SmallButton("ext", if (onlyActions) "Open on GitHub" else "Open posted text") { Links.open(context, url) } }
        }
    }
    ConfirmDialog(confirm) { confirm = null }
}

@Composable
private fun ChipRow(label: String, items: List<Pair<String, String>>, value: String, enabled: Boolean, onPick: (String) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text(label, fontSize = Type.small, color = LocalLp.current.ink3)
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            for ((id, text) in items) FilterChip(selected = value == id, onClick = { onPick(id) }, enabled = enabled, label = { Text(text, fontSize = Type.small) })
        }
    }
}

/** Ticks of the actions Post also runs (Suggestions.tsx `ActionTicks`); request_reviewers keeps its editable reviewers. */
@Composable
private fun ActionTicks(options: List<JsonObject>, actions: List<JsonObject>, alone: Boolean, enabled: Boolean, onChange: (List<JsonObject>) -> Unit) {
    if (options.isEmpty()) return
    val c = LocalLp.current
    val label = if (alone) "Actions" else "After posting, also"
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text("$label:", fontSize = Type.small, color = c.ink3)
        for (o in options) {
            val kind = actionKind(o)
            val current = actions.firstOrNull { actionKind(it) == kind }
            fun set(value: JsonObject?) = onChange(actions.filter { actionKind(it) != kind } + listOfNotNull(value))
            Row(Modifier.fillMaxWidth().heightIn(min = 44.dp).clickable(enabled = enabled, role = Role.Checkbox) { set(if (current != null) null else o) }, verticalAlignment = Alignment.CenterVertically) {
                Checkbox(checked = current != null, onCheckedChange = null, enabled = enabled)
                Text(if (kind == "request_reviewers" && current != null) "request reviews from" else describeAction(current ?: o), Modifier.padding(start = 6.dp), fontSize = Type.small, color = c.ink)
            }
            if (kind == "request_reviewers" && current != null) {
                var text by remember(o) { mutableStateOf(reviewersText(current)) }
                OutlinedTextField(text, { v ->
                    text = v
                    val (users, teams) = parseReviewers(v)
                    // An empty field keeps the last reviewers (untick the box to drop the request).
                    if (users.isNotEmpty() || teams.isNotEmpty()) set(requestReviewers(users, teams))
                }, Modifier.fillMaxWidth().padding(start = 40.dp), enabled = enabled, label = { Text("Reviewers") }, singleLine = true)
            }
        }
    }
}

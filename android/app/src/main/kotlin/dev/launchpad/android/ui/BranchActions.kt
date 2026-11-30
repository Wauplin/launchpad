package dev.launchpad.android.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.heightIn
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.launchpad.android.Graph
import dev.launchpad.android.data.LpJson
import dev.launchpad.android.data.Sends
import dev.launchpad.android.gen.Session
import dev.launchpad.android.gen.TaskWorktree
import dev.launchpad.android.gen.WorktreeInfo
import dev.launchpad.android.net.HomeException
import kotlinx.coroutines.launch
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.net.URLEncoder

// A finished agent's branch on Today (web/src/features/today/TodayCards.tsx `useBranch`, `MergeButton`,
// `FixMergeButton`): Merge when it is safe from a card, Fix when a merge stopped, else Changes (in the browser).

private fun enc(s: String) = URLEncoder.encode(s, "UTF-8").replace("+", "%20")

/** The primary branch of a session's worktrees and what a card may do with it. */
data class BranchState(val w: WorktreeInfo?, val t: TaskWorktree?, val safe: Boolean, val stopped: Boolean, val work: Boolean, val facts: String?, val reason: String?)

/** `useBranch`: safe = Done, saved on Home, branch on Home, nothing uncommitted, base unchanged, not handed off, commits ahead. */
fun branchState(s: Session?, worktrees: List<WorktreeInfo>): BranchState {
    val w = worktrees.firstOrNull { it.worktree.primary } ?: worktrees.firstOrNull()
    val t = w?.worktree
    val base = t?.base_branch
    val safe = s != null && s.status == "waiting" && s.unsaved == null && w != null && !w.head.isNullOrEmpty() && w.away == null && t != null && base != null &&
        (if (t.state == "active") w.exists else t.state == "removed" && w.on_home) && t.merge == null && t.pull_request == null && t.predraft_id == null &&
        w.ahead > 0 && w.dirty_files == 0.0 && w.behind == 0.0 && !w.unpushed && t.push_note == null
    fun n(x: Double) = x.toInt()
    val facts = if (w != null && t != null) listOf(
        if (w.ahead > 0) "${n(w.ahead)} commit${if (n(w.ahead) == 1) "" else "s"} ahead of ${base ?: "base"}" else t.merged?.let { "merged into ${it.into}" } ?: "no new commit",
        if (w.dirty_files > 0) "${n(w.dirty_files)} uncommitted" else "",
        if (w.behind > 0) "$base moved" else "",
        if (w.unpushed || t.push_note != null || s?.unsaved != null) "not on Home yet" else "",
    ).filter { it.isNotEmpty() }.joinToString(" · ") else null
    val handedOff = w != null && t != null && w.dirty_files == 0.0 && (t.predraft_id != null || t.pull_request != null || (t.merged != null && w.ahead == 0.0))
    val work = w != null && (w.dirty_files > 0 || (w.ahead > 0 && !handedOff))
    val stopped = t?.merge != null && t.merge.phase != "waiting"
    return BranchState(w, t, safe, stopped, work, facts, t?.merge?.takeIf { stopped }?.reason)
}

/** Merge, Fix or Changes of a finished agent, with its branch line; Merge asks with the action's confirmation. */
@Composable
fun BranchActions(sessionId: String, session: Session?) {
    val c = LocalLp.current
    val context = LocalContext.current
    var worktrees by remember(sessionId) { mutableStateOf<List<WorktreeInfo>?>(null) }
    var nonce by remember { mutableIntStateOf(0) }
    var confirming by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    LaunchedEffect(sessionId, nonce, session?.status_since) {
        worktrees = runCatching { Graph.home.get("/api/sessions/${enc(sessionId)}/worktrees", ListSerializer(WorktreeInfo.serializer())) }.getOrNull() ?: worktrees
    }
    val b = branchState(session, worktrees ?: return)
    val t = b.t ?: return
    val base = t.base_branch ?: "the base branch"
    val query = "?session=${enc(t.sessions.lastOrNull() ?: sessionId)}"
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        if (b.stopped) Text("Not merged into $base: ${b.reason ?: ""}", fontSize = Type.small, color = c.attn, fontWeight = FontWeight.SemiBold, maxLines = 3)
        b.facts?.let { Text("${t.branch} · $it", fontSize = Type.small, color = c.ink2, maxLines = 2) }
        when {
            b.stopped -> OutlinedButton(onClick = {
                busy = true
                Graph.scope.launch {
                    try { Graph.home.write("POST", "/api/worktrees/${enc(t.id)}/fix$query"); Graph.toast("Sent to the agent"); nonce++ }
                    catch (e: HomeException) { Graph.toast(if (e.uncertain) "No answer from Home: check the agent before trying again" else e.message ?: "Not sent") }
                    finally { busy = false }
                }
            }, enabled = !busy, modifier = Modifier.heightIn(min = 44.dp)) { Text("Fix") }
            b.safe -> OutlinedButton(onClick = { confirming = true }, enabled = !busy, modifier = Modifier.heightIn(min = 44.dp)) { Text("Merge") }
            b.work -> OutlinedButton(onClick = { openInBrowser(context, "/agents?session=${enc(sessionId)}&view=changes&ws=${enc(Graph.repo.workspaceId.value)}") }, modifier = Modifier.heightIn(min = 44.dp)) { Text("Changes ↗") }
        }
    }
    if (confirming) androidx.compose.material3.AlertDialog(
        onDismissRequest = { confirming = false },
        title = { Text("Merge ${t.branch} into $base?") },
        text = { Text("Home pushes the reviewed commit of ${t.branch} to $base on the folder's remote, then fast-forwards $base on Home. If ${t.branch} changed since, nothing is merged; if $base moved, the agent rebases first.") },
        confirmButton = {
            Button(onClick = {
                confirming = false
                busy = true
                val head = b.w?.head ?: return@Button
                Graph.scope.launch {
                    try {
                        val r = LpJson.decodeFromJsonElement(WorktreeInfo.serializer(), Graph.home.write("POST", "/api/worktrees/${enc(t.id)}/merge$query", buildJsonObject { put("head", head) }))
                        when {
                            r.worktree.merged != null -> { Graph.toast("Merged into $base"); Sends.action("session.seen", mapOf("id" to sessionId)) }
                            r.worktree.merge?.phase == "waiting" -> Graph.toast(r.worktree.merge.reason)
                        }
                        nonce++
                    } catch (e: HomeException) {
                        Graph.toast(if (e.uncertain) "No answer from Home: check the branch before merging again" else e.message ?: "Not merged")
                    } catch (_: kotlinx.serialization.SerializationException) { nonce++ } finally { busy = false }
                }
            }) { Text("Merge into $base") }
        },
        dismissButton = { androidx.compose.material3.TextButton(onClick = { confirming = false }) { Text("Cancel") } },
    )
}

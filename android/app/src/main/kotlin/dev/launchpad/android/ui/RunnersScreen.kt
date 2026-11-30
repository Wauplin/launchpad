package dev.launchpad.android.ui

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.launchpad.android.Graph
import dev.launchpad.android.data.LpJson
import dev.launchpad.android.data.canSelfUpdate
import dev.launchpad.android.data.homeVersionLabel
import dev.launchpad.android.data.str
import dev.launchpad.android.gen.Actions
import dev.launchpad.android.gen.CliUpdate
import dev.launchpad.android.gen.CliUpdates
import dev.launchpad.android.gen.HomeUpdate
import dev.launchpad.android.gen.RunnerStatus
import dev.launchpad.android.gen.Status
import dev.launchpad.android.net.HomeException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.KSerializer
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.put
import java.net.URLEncoder

// Settings → Home and runners (web/src/features/settings/RunnersView.tsx, HomeUpdateCard.tsx, RunnerUpdate.tsx,
// RunnerNetwork.tsx, CliUpdates.tsx): Home updates, the runners with Approve / Refuse / Remove, Update and Check
// network, and agent CLI updates. Adding a runner (its install command), exit routes, Burst and Recall stay in the browser.

private fun enc(s: String) = URLEncoder.encode(s, "UTF-8").replace("+", "%20")

/** The action list's confirmation with its `{name}` values filled (the web's `actionConfirm`). */
fun actionConfirm(name: String, vars: Map<String, String>): String =
    (Actions.get(name)?.confirm ?: "").replace(Regex("\\{(\\w+)\\}")) { m -> vars[m.groupValues[1]] ?: m.value }

private fun <T> decode(s: KSerializer<T>, json: JsonElement): T? = runCatching { LpJson.decodeFromJsonElement(s, json) }.getOrNull()

private fun openUrl(context: android.content.Context, url: String) {
    runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
}

/** The web's `Badge`: a short state in a pill. */
@Composable
fun Badge(text: String, tone: String = "neutral") {
    val c = LocalLp.current
    val (bg, fg) = when (tone) {
        "ok" -> c.sunk to c.ok
        "attn" -> c.attnSoft to c.attn
        "teal" -> c.tealSoft to c.tealInk
        "work" -> c.workSoft to c.work
        "danger" -> c.sunk to c.danger
        else -> c.sunk to c.ink2
    }
    Text(text, Modifier.clip(RoundedCornerShape(6.dp)).background(bg).padding(horizontal = 6.dp, vertical = 1.dp), fontSize = Type.tiny, fontWeight = FontWeight.SemiBold, color = fg, maxLines = 1)
}

@Composable
fun RunnersScreen() {
    val runners = rememberRunners()
    val homeUpdate = rememberRead("home-update", "/api/home/update", HomeUpdate.serializer())
    val cli = rememberRead("cli-updates", "/api/cli-updates", CliUpdates.serializer())
    val status = quietRead("status", "/api/status") { Graph.home.get(it, Status.serializer()) }
    var home by remember { mutableStateOf<HomeUpdate?>(null) }
    var cliNow by remember { mutableStateOf<CliUpdates?>(null) }
    val u = home ?: homeUpdate.value
    Page("Home and runners", actions = { BrowserGlyph("/settings/runners") }) {
        item { Muted("This is Home: it keeps every record and runs no agents. Runners run them: your own Linux machines, and Burst jobs that Home starts when none of them takes a launch.", Modifier.padding(16.dp)) }
        if (u == null) item { ReadState(homeUpdate, "Home updates") }
        else if (u.unsupported == null) item { HomeUpdateSection(u) { home = it } }
        item { ReadState(runners, "runners") }
        runners.value?.let { list ->
            item { RunnersSection(list, status?.commit ?: "", runners.reload) }
        }
        item {
            val d = cliNow ?: cli.value
            if (d == null) ReadState(cli, "agent CLI updates") else CliUpdatesSection(d) { cliNow = it }
        }
        item {
            val context = LocalContext.current
            PlaceRow("ext", "Exit routes, Burst and Recall ↗") { openInBrowser(context, "/settings/runners?ws=${enc(Graph.repo.workspaceId.value)}") }
        }
        if (u?.unsupported != null) item { Muted("Home updates: ${u.unsupported}", Modifier.padding(16.dp)) }
    }
}

// ------------------------------------------------------------------------------------------------ Home updates

@Composable
private fun HomeUpdateSection(u: HomeUpdate, set: (HomeUpdate) -> Unit) {
    val c = LocalLp.current
    val context = LocalContext.current
    val failed = u.stage in listOf("BUILD_ERROR", "RUNTIME_ERROR", "CONFIG_ERROR", "NO_APP_FILE")
    SettingsSection("Home updates", end = {
        SmallButton(null, "Check for updates") {
            Graph.scope.launch { settingsWrite { Graph.home.runAction("home.check-update") }?.let { decode(HomeUpdate.serializer(), it) }?.let(set) }
        }
    }) {
        Text(
            "Home's Space installs ${u.deployed?.let { homeVersionLabel(u.channel, it) } ?: "an unknown version"} (${if (u.channel == "main") "CI packages of main" else "GitHub releases"}) and runs build ${u.running.take(8)}." +
                (u.checked_at?.let { " Checked ${ago(it)}; Home checks every hour." } ?: " Home checks every hour."),
            fontSize = Type.body, color = c.ink2,
        )
        u.error?.let { Text("Check failed: $it", fontSize = Type.small, color = c.danger) }
        if (failed && u.pending != null && u.running != u.pending.commit) Text("The Space stopped in ${u.stage}: Home still runs its previous build. Read the Space's logs on the Hub, then update again or run deploy.sh.", fontSize = Type.small, color = c.danger)
        if (u.building) Text("The Space builds the update (${u.stage ?: "starting"}): Home restarts with it in a few minutes.", fontSize = Type.small, fontWeight = FontWeight.SemiBold, color = c.tealInk)
        PendingUpdate(u, set)
        val latest = u.latest
        if (latest != null && u.available && !u.building) {
            val v = homeVersionLabel(u.channel, latest.version)
            var runners by remember { mutableStateOf(true) }
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(c.attnSoft).padding(10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(
                    "$v is available (${ago(latest.at)}" + (latest.behind?.toInt()?.let { ", $it newer ${if (it == 1) "commit" else "commits"} on main" } ?: "") + ").",
                    fontSize = Type.small, fontWeight = FontWeight.SemiBold, color = c.attn,
                )
                if (latest.url.isNotEmpty()) TextButton(onClick = { openUrl(context, latest.url) }) { Text(if (u.channel == "main") "Changes ↗" else "Release notes ↗", fontSize = Type.small) }
                Text("Home first pauses changes and saves a checked backup, then the Space rebuilds and restarts: changes stay paused for several minutes (windows show it; drafts are kept). Agents keep running on their runners.", fontSize = Type.small, color = c.ink2)
                ConfirmButton("Update Home to $v", actionConfirm("home.update", mapOf("version" to v)), icon = "download", filled = true) {
                    Graph.scope.launch {
                        settingsWrite { Graph.home.runAction("home.update", input = buildJsonObject { put("version", latest.version); put("update_runners", runners) }) }
                            ?.let { decode(HomeUpdate.serializer(), it) }?.let(set)
                    }
                }
                CheckRow("Then update the runners", runners) { runners = it }
                Muted("Once Home runs the new build, each connected runner with another build updates itself when none of its agents is in a turn (for 24 hours).")
            }
        } else if (u.error == null && !u.building && latest != null) Muted("Home is up to date.")
    }
}

@Composable
private fun PendingUpdate(u: HomeUpdate, set: (HomeUpdate) -> Unit) {
    val c = LocalLp.current
    val p = u.pending ?: return
    val v = homeVersionLabel(u.channel, p.version)
    if (p.phase == "failed") {
        Text("Update to $v stopped ${ago(p.requested_at)}: ${p.error ?: "no reason recorded"} Home kept its build and accepts changes.", fontSize = Type.small, color = c.danger)
        return
    }
    val done = u.running == p.commit
    val asked = p.runners_updated.size
    val runners = when {
        !p.update_runners -> "Runners stay as they are: update them below."
        done -> (if (asked > 0) "$asked ${if (asked == 1) "runner" else "runners"} asked to update. " else "") + "Runners with another build that connect until ${when_(p.requested_at + 86_400_000)} update too."
        else -> "The runners update once Home runs it."
    }
    val waiting = p.phase == "replacing" && !done
    Text(
        "Update to $v started ${ago(p.requested_at)}" + (if (done) ": Home runs it." else if (waiting) ": its final backup is saved and checked; changes are paused until the new Home runs." else ".") + " $runners",
        fontSize = Type.small, color = c.ink2,
    )
    if (waiting) {
        Muted("Changes resume only once the update can no longer replace Home: when the new version runs, or after Cancel update puts the previous version back on the Space (it usually restarts with it; nothing is lost).")
        ConfirmButton("Cancel update", actionConfirm("home.update-cancel", emptyMap())) {
            Graph.scope.launch { settingsWrite { Graph.home.runAction("home.update-cancel") }?.let { decode(HomeUpdate.serializer(), it) }?.let(set) }
        }
    }
}

// ------------------------------------------------------------------------------------------------ runners

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun RunnersSection(list: List<RunnerStatus>, homeCommit: String, reload: () -> Unit) {
    val c = LocalLp.current
    val context = LocalContext.current
    val pending = list.filter { it.runner.state == "pending" }
    val approved = list.filter { it.runner.state == "approved" }
    SettingsSection(if (approved.isNotEmpty()) "Runners · ${approved.size}" else "Runners", end = {
        SmallButton("plus", "Add a runner ↗") { openInBrowser(context, "/settings/runners?ws=${enc(Graph.repo.workspaceId.value)}") }
    }) {
        for (r in pending) androidx.compose.runtime.key(r.runner.id) {
            val name = r.runner.name
            var menu by remember { mutableStateOf(false) }
            var refusing by remember { mutableStateOf(false) }
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(c.attnSoft).padding(10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(name, fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink)
                    Badge("waiting for approval", "attn")
                }
                Text("${r.runner.os} · asked ${ago(r.runner.created_at)} · approve only if its terminal shows this code", fontSize = Type.small, color = c.ink3)
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(r.runner.code, Modifier.weight(1f), fontSize = Type.title, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.SemiBold, color = c.ink)
                    ConfirmButton("Approve", "Lets $name run agents for this Home. Approve only if the terminal shows ${r.runner.code}.", filled = true) {
                        Graph.scope.launch { if (settingsWrite("Approved $name") { Graph.home.write("POST", "/api/runners/${enc(r.runner.id)}/approve", buildJsonObject {}) } != null) reload() }
                    }
                    Box {
                        IconAction("more", "More actions for $name", { menu = true })
                        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                            DropdownMenuItem(text = { Text("Refuse", color = c.danger) }, onClick = { menu = false; refusing = true })
                        }
                    }
                }
            }
            if (refusing) androidx.compose.material3.AlertDialog(
                onDismissRequest = { refusing = false },
                text = { Text("Refuses this request.") },
                confirmButton = { androidx.compose.material3.Button(onClick = { refusing = false; Graph.scope.launch { if (settingsWrite { Graph.home.write("DELETE", "/api/runners/${enc(r.runner.id)}") } != null) reload() } }) { Text("Refuse") } },
                dismissButton = { TextButton(onClick = { refusing = false }) { Text("Cancel") } },
            )
        }
        if (approved.isEmpty() && pending.isEmpty()) Muted("No runner yet. Until you add one, launches go to Burst when it is on. Add a runner opens the install command in the browser.")
        for (r in approved) androidx.compose.runtime.key(r.runner.id) {
            HorizontalDivider(color = c.line2)
            RunnerRow(r, homeCommit, reload)
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun RunnerRow(r: RunnerStatus, homeCommit: String, reload: () -> Unit) {
    val c = LocalLp.current
    val name = r.runner.name
    val differs = r.network_check?.ok == false
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(name, fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink)
                    if (!r.refused.isNullOrEmpty()) Badge("refused", "attn") else if (r.connected) Badge("connected", "ok") else Badge("offline")
                    if (r.runner.capabilities.vm) Badge("Local VM", "teal")
                    if (r.runner.capabilities.docker) Badge("Docker", "teal")
                    if (r.compat == "outdated") Badge("Update this runner", "attn")
                    if (differs) Badge("network differs", "attn")
                    if (r.guard?.paused == true) Badge("paused", "attn")
                }
                Text(
                    if (!r.refused.isNullOrEmpty()) "Home refuses it: ${r.refused}"
                    else r.runner.os + (r.runner.last_seen_at?.let { " · last connected ${ago(it)}" } ?: "") + (if (r.runner.commit.isNotEmpty()) " · build ${r.runner.commit.take(8)}" else ""),
                    fontSize = Type.small, color = c.ink3,
                )
            }
            ConfirmButton("Remove", "Disconnects $name; it must pair again. Its sessions stay on Home.", confirmLabel = "Remove runner", icon = "trash") {
                Graph.scope.launch { if (settingsWrite("Removed $name") { Graph.home.write("DELETE", "/api/runners/${enc(r.runner.id)}") } != null) reload() }
            }
        }
        if (r.compat == "outdated") UpdateRunner(r, homeCommit)
        if (r.connected || r.network_check != null) RunnerNetwork(r, reload)
    }
}

/** The web's `updateLabel` of a runner update (`runner_update` of the runner's status). */
fun runnerUpdateLabel(u: JsonObject): String = when (u.str("state")) {
    "waiting" -> {
        val n = (u["running"] as? JsonPrimitive)?.doubleOrNull?.toInt() ?: 0
        if (n == 0) "Starting the update…" else "Updates when ${if (n == 1) "its agent finishes its turn" else "its $n agents finish their turn"}"
    }
    "downloading" -> "Downloading Home's build…"
    "restarting" -> "Restarting with Home's build…"
    "failed" -> "Update failed: ${u.str("error") ?: ""}"
    else -> ""
}

@Composable
private fun UpdateRunner(r: RunnerStatus, homeCommit: String) {
    val c = LocalLp.current
    val context = LocalContext.current
    val name = r.runner.name
    val oneClick = canSelfUpdate(r)
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(c.attnSoft).padding(10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(
            "Update $name. Its build${if (r.runner.commit.isNotEmpty()) " (${r.runner.commit.take(8)})" else ""} differs from Home's (${homeCommit.take(8)}): its running sessions continue, but it takes no new session until it runs Home's build.",
            fontSize = Type.small, color = c.ink2,
        )
        if (oneClick) {
            Text("Update it from here: $name downloads Home's build and restarts as soon as none of its agents is in a turn.", fontSize = Type.small, color = c.ink2)
            UpdateControls(r)
            TextButton(onClick = { openInBrowser(context, "/settings/runners?ws=${enc(Graph.repo.workspaceId.value)}") }) { Text("Update by hand ↗", fontSize = Type.small) }
        } else {
            Text("In a terminal on $name, run the install command again (in the browser): it downloads Home's build, replaces the runner and restarts it; the runner stays paired. The restart interrupts the turns running on $name: update it when its agents are done. Once updated, it updates with one click next time.", fontSize = Type.small, color = c.ink2)
            TextButton(onClick = { openInBrowser(context, "/settings/runners?ws=${enc(Graph.repo.workspaceId.value)}") }) { Text("Install command ↗", fontSize = Type.small) }
        }
    }
}

/**
 * Update NAME and its progress: the runner's status is read once, then every 4 s only while an update runs and this
 * page is open (the effect stops with the page).
 */
@Composable
private fun UpdateControls(r: RunnerStatus) {
    val c = LocalLp.current
    val id = r.runner.id
    val name = r.runner.name
    var update by remember(id) { mutableStateOf<JsonObject?>(null) }
    var nonce by remember(id) { mutableIntStateOf(0) }
    LaunchedEffect(id, r.connected, nonce) {
        if (!r.connected) return@LaunchedEffect
        while (true) {
            val st = try { Graph.home.get("/api/runners/${enc(id)}/status", Status.serializer()) } catch (_: HomeException) { null }
            update = st?.runner_update as? JsonObject
            val running = update?.str("state")?.let { it != "failed" } ?: false
            if (st == null || !running) break
            delay(4000)
        }
    }
    val u = update
    if (u != null && u.str("state") != "failed") {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(runnerUpdateLabel(u), Modifier.weight(1f), fontSize = Type.small, fontWeight = FontWeight.SemiBold, color = c.tealInk)
            if (u.str("state") == "waiting") SmallButton(null, "Cancel") {
                Graph.scope.launch { settingsWrite { Graph.home.runAction("runner.cancel-update", mapOf("id" to id)) }; nonce++ }
            }
        }
    } else {
        ConfirmButton("Update $name", "Installs Home's build on $name and restarts it as soon as none of its agents is in a turn. Its open terminals close; its sessions continue after the restart.", icon = "download", filled = true) {
            Graph.scope.launch { settingsWrite { Graph.home.runAction("runner.update", mapOf("id" to id), buildJsonObject {}) }; nonce++ }
        }
        if (u != null) Text(runnerUpdateLabel(u), fontSize = Type.small, color = c.danger)
    }
}

private val METHOD = mapOf("jail" to "jail", "vm" to "Local VM", "burst" to "Burst")

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun RunnerNetwork(r: RunnerStatus, reload: () -> Unit) {
    val c = LocalLp.current
    val check = r.network_check
    Column(Modifier.padding(start = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (check == null) Text("Network not checked yet.", Modifier.weight(1f), fontSize = Type.small, color = c.ink2)
            else FlowRow(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text("Network", fontSize = Type.small, color = c.ink2)
                if (check.ok) Badge("same as everywhere", "ok") else Badge("differs", "attn")
                Text("${METHOD[check.method] ?: check.method} · checked ${ago(check.at)}", fontSize = Type.small, color = c.ink3)
            }
            SmallButton(null, if (check == null) "Check network" else "Check again", enabled = r.connected) {
                Graph.scope.launch { if (settingsWrite { Graph.home.runAction("runner.check-network", mapOf("id" to r.runner.id), buildJsonObject {}) } != null) reload() }
            }
        }
        if (!r.connected) Muted("${r.runner.name} is offline")
        check?.items?.filter { !it.ok }?.forEach { i ->
            Text("${if (i.required) "✕" else "–"} ${i.label}: ${i.detail}", fontSize = Type.small, color = if (i.required) c.danger else c.ink3)
        }
    }
}

// ------------------------------------------------------------------------------------------------ agent CLI updates

private val CLI_STATE = mapOf(
    "approval" to ("waits for approval" to "attn"), "queued" to ("queued" to "neutral"), "requested" to ("waits for its agents" to "work"),
    "installing" to ("installing" to "work"), "done" to ("updated" to "ok"), "failed" to ("failed" to "danger"), "manual" to ("update it yourself" to "attn"),
)

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun CliUpdatesSection(d: CliUpdates, set: (CliUpdates) -> Unit) {
    val c = LocalLp.current
    val context = LocalContext.current
    SettingsSection("Agent CLI updates", end = {
        SmallButton(null, "Check now") { Graph.scope.launch { settingsWrite { Graph.home.runAction("cli-update.check") }?.let { decode(CliUpdates.serializer(), it) }?.let(set) } }
    }) {
        Text(
            "Home reads the newest version of each agent CLI on npm every six hours${d.checked_at?.let { " (last ${ago(it)})" } ?: ""}. Each runner installs a newer release of the same major version on its own once no agent there is in a turn; a new major version waits for your approval on Today. Burst and Home's Space use the versions of Home's image.",
            fontSize = Type.small, color = c.ink2,
        )
        for (h in d.harnesses) {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(h.name, fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink)
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    for ((on, label) in listOf(true to "Automatic", false to "Off")) FilterChip(selected = h.auto == on, onClick = {
                        if (h.auto != on) Graph.scope.launch {
                            settingsWrite { Graph.home.runAction("cli-update.auto", input = buildJsonObject { put("harness", h.harness); put("on", on) }) }?.let { decode(CliUpdates.serializer(), it) }?.let(set)
                        }
                    }, label = { Text(label, fontSize = Type.small) })
                }
                Muted(h.error?.let { "Check failed: $it" } ?: if (h.auto) (h.latest?.let { "Newest on npm: $it (${h.npm})" } ?: h.npm) else "Runners keep the version they have.")
            }
        }
        val recent = d.updates.take(6)
        if (recent.isNotEmpty()) {
            Text("Recent updates", fontSize = Type.small, fontWeight = FontWeight.SemiBold, color = c.ink3)
            for (u in recent) {
                HorizontalDivider(color = c.line2)
                CliUpdateRow(u, d.harnesses.firstOrNull { it.harness == u.harness }?.name ?: u.harness, set) { openUrl(context, u.changelog) }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun CliUpdateRow(u: CliUpdate, harness: String, set: (CliUpdates) -> Unit, notes: () -> Unit) {
    val c = LocalLp.current
    val context = LocalContext.current
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp), itemVerticalAlignment = Alignment.CenterVertically) {
            Text("$harness ${u.version}", fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink)
            TextButton(onClick = notes) { Text("Release notes ↗", fontSize = Type.small) }
            if (u.runners.any { it.state == "approval" }) ConfirmButton("Approve", actionConfirm("cli-update.approve", mapOf("version" to u.version)), filled = true) {
                Graph.scope.launch { settingsWrite { Graph.home.runAction("cli-update.approve", mapOf("id" to u.id), buildJsonObject {}) }?.let { decode(CliUpdates.serializer(), it) }?.let(set) }
            }
            if (u.runners.any { it.state == "failed" || it.state == "manual" }) ConfirmButton("Retry", actionConfirm("cli-update.retry", mapOf("version" to u.version))) {
                Graph.scope.launch { settingsWrite { Graph.home.runAction("cli-update.retry", mapOf("id" to u.id), buildJsonObject {}) }?.let { decode(CliUpdates.serializer(), it) }?.let(set) }
            }
        }
        for (e in u.runners) {
            val (label, tone) = CLI_STATE[e.state] ?: (e.state to "neutral")
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(e.runner, fontSize = Type.small, fontWeight = FontWeight.SemiBold, color = c.ink)
                Text("${e.from ?: "?"} → ${u.version}", fontSize = Type.small, color = c.ink3)
                Badge(label + if (e.state == "requested" && e.running > 0) " (${e.running.toInt()} working)" else "", tone)
                Text(ago(e.at), fontSize = Type.small, color = c.ink3)
            }
            if (e.error != null && e.state != "done") Text(e.error, fontSize = Type.small, color = c.ink2)
            if (e.state == "manual" && e.command != null) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(e.command, Modifier.weight(1f).horizontalScroll(rememberScrollState()), fontSize = Type.small, fontFamily = FontFamily.Monospace, color = c.ink, maxLines = 1, softWrap = false)
                SmallButton("copy", "Copy") { copyText(context, "Command", e.command) }
            }
        }
    }
}

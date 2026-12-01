package dev.launchpad.android.ui

import android.content.Context
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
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
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.launchpad.android.Graph
import dev.launchpad.android.data.plural
import dev.launchpad.android.data.runnersRowState
import dev.launchpad.android.gen.Checklist
import dev.launchpad.android.gen.Connection
import dev.launchpad.android.gen.Hook
import dev.launchpad.android.gen.Preset
import dev.launchpad.android.gen.Profile
import dev.launchpad.android.gen.RunnerStatus
import dev.launchpad.android.net.HomeException
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer

// Settings (web/src/features/settings/PhoneSettings.tsx and nav.ts): the phone's list of Settings pages with the
// state of each, and the helpers the native Settings pages share (sections, save marks, confirmations).

/** `GET /api/settings/shared` (web lib/queries `SharedSettings`). */
@Serializable
data class SharedSettings(val presets: List<Preset> = emptyList(), val worktrees_keep: Double = 0.0)

/** `GET /api/config`, only what the phone reads: the profiles and config.toml's error. */
@Serializable
data class ConfigProfiles(val config: ProfilesPart = ProfilesPart(), val error: String? = null)

@Serializable
data class ProfilesPart(val profiles: List<Profile> = emptyList())

/** `GET /api/connections` (web ConnectionsView `ConnectionsOverview`). */
@Serializable
data class ConnectionsOverview(
    val here: Boolean = false,
    val origin: String = "",
    val names: List<String> = emptyList(),
    val connections: List<Connection> = emptyList(),
    val hooks: List<Hook> = emptyList(),
)

@Composable
fun rememberRunners() = rememberRead("runners", "/api/runners", ListSerializer(RunnerStatus.serializer()), "runners")

@Composable
fun rememberSharedSettings() = rememberRead("shared-settings", "/api/settings/shared", SharedSettings.serializer())

@Composable
fun rememberConfigProfiles() = rememberRead("config-profiles", "/api/config", ConfigProfiles.serializer())

/** Settings pages that stay in the browser: they handle tokens, logins or the tour. */
private fun browserPage(context: Context, path: String) = openInBrowser(context, "$path?ws=${android.net.Uri.encode(Graph.repo.workspaceId.value)}")

/** Settings (the phone website's list): Workspace, Agents, Integrations, Machines, This device, Help, Setup. */
@Composable
fun SettingsScreen() {
    val context = LocalContext.current
    val workspace by Graph.repo.workspaceId.collectAsStateWithLifecycle()
    val workspaces by Graph.repo.workspaces.collectAsStateWithLifecycle()
    val settings by Graph.store.settings.collectAsStateWithLifecycle()
    val config = rememberConfigProfiles()
    val shared = rememberSharedSettings()
    val runners = rememberRunners()
    val setup = rememberRead("setup-checklist", "/api/setup/checklist", Checklist.serializer())
    Page("Settings") {
        item { SectionTitle("Workspace") }
        item { PlaceRow("folder", "Workspace", workspaces.firstOrNull { it.id == workspace }?.name) { Graph.nav.open(Route.WorkspaceSettings) } }
        item { SectionTitle("Agents") }
        item {
            val n = config.value?.config?.profiles?.size
            PlaceRow("agents", "Profiles", n?.let { plural(it, "profile") }, attn = n == 0) { Graph.nav.open(Route.Profiles) }
        }
        item { PlaceRow("preset", "Presets", shared.value?.presets?.size?.let { plural(it, "preset") }) { Graph.nav.open(Route.Presets) } }
        item { PlaceRow("clock", "Usage") { Graph.nav.open(Route.Usage) } }
        item { SectionTitle("Integrations") }
        item { PlaceRow("pr", "GitHub ↗") { browserPage(context, "/settings/github") } }
        item { PlaceRow("send", "Slack ↗") { browserPage(context, "/settings/slack") } }
        item { PlaceRow("sliders", "Tools ↗") { browserPage(context, "/settings/tools") } }
        item { PlaceRow("send", "Connections") { Graph.nav.open(Route.Connections) } }
        item { SectionTitle("Machines") }
        item {
            val state = runners.value?.let { runnersRowState(it) }
            PlaceRow("window", "Home and runners", state?.first, attn = state?.second == true) { Graph.nav.open(Route.Runners) }
        }
        item { SectionTitle("This device") }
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
            HorizontalDivider(color = LocalLp.current.line2)
        }
        item { PlaceRow("window", "This phone", "Notifications, sign out") { Graph.nav.open(Route.ThisPhone) } }
        item { SectionTitle("Help") }
        item { PlaceRow("info", "Onboarding ↗") { browserPage(context, "/settings/onboarding") } }
        item { SectionTitle("Setup") }
        item {
            val left = setup.value?.required_left?.toInt()
            PlaceRow("check", "Setup checklist", left?.let { if (it > 0) "${plural(it, "step")} left" else "Done" }, attn = (left ?: 0) > 0) { Graph.nav.open(Route.Setup) }
        }
    }
}

// ------------------------------------------------------------------------------------------------ shared parts

/** A section of a Settings page (the web's `Card` on the phone: a heading line, then its content). */
@Composable
fun SettingsSection(title: String, end: @Composable RowScope.() -> Unit = {}, content: @Composable ColumnScope.() -> Unit) {
    val c = LocalLp.current
    Column {
        Row(Modifier.fillMaxWidth().heightIn(min = 44.dp).padding(start = 16.dp, end = 12.dp, top = 12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(title, Modifier.weight(1f).semantics { heading() }, fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink)
            end()
        }
        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(10.dp), content = content)
        HorizontalDivider(color = c.line2)
    }
}

/** The inline save state of a field that saves on its own (the web's `SaveMark`). */
class SaveState {
    var state by mutableStateOf("idle")
    var error by mutableStateOf<String?>(null)

    /** Runs one save; a write whose answer never came is shown as uncertain and never repeated here. */
    suspend fun run(block: suspend () -> Unit): Boolean {
        state = "saving"; error = null
        return try {
            block(); state = "saved"; true
        } catch (e: HomeException) {
            state = "error"
            error = if (e.uncertain) "No answer from Home: check the page before trying again" else e.message ?: "Not saved"
            false
        }
    }
}

@Composable
fun SaveMark(s: SaveState) {
    val c = LocalLp.current
    when (s.state) {
        "saving" -> Text("Saving…", fontSize = Type.tiny, color = c.ink3)
        "saved" -> Text("✓ Saved", fontSize = Type.tiny, color = c.ok)
        "error" -> Text(s.error ?: "Not saved", fontSize = Type.tiny, color = c.danger)
    }
}

/**
 * The web's `ConfirmButton`: the button, then a dialog with the consequence and the confirm button (its own label, by
 * default the button's), and Cancel.
 */
@Composable
fun ConfirmButton(label: String, consequence: String, confirmLabel: String = label, icon: String? = null, filled: Boolean = false, enabled: Boolean = true, onConfirm: () -> Unit) {
    var asking by remember { mutableStateOf(false) }
    SmallButton(icon, label, filled = filled, enabled = enabled) { asking = true }
    if (asking) AlertDialog(
        onDismissRequest = { asking = false },
        text = { Text(consequence) },
        confirmButton = { Button(onClick = { asking = false; onConfirm() }) { Text(confirmLabel) } },
        dismissButton = { TextButton(onClick = { asking = false }) { Text("Cancel") } },
    )
}

/** A write of a Settings page: Home's error, or the uncertain line, as a toast. True when Home answered. */
suspend fun <T> settingsWrite(done: String? = null, block: suspend () -> T): T? = try {
    block().also { done?.let { Graph.toast(it) } }
} catch (e: HomeException) {
    Graph.toast(if (e.uncertain) "No answer from Home: check this page before trying again" else e.message ?: "Home did not answer")
    null
}

fun copyText(context: Context, what: String, text: String) {
    context.getSystemService(android.content.ClipboardManager::class.java)?.setPrimaryClip(android.content.ClipData.newPlainText(what, text))
    Graph.toast("$what copied")
}

/** ↗ in a Settings page's bar: its exact page in the browser. */
@Composable
fun BrowserGlyph(path: String) {
    val context = LocalContext.current
    TextButton(onClick = { browserPage(context, path) }) { Text("↗", fontSize = Type.title) }
}

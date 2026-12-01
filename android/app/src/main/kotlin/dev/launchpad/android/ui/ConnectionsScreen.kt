package dev.launchpad.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.launchpad.android.Graph
import dev.launchpad.android.data.LpJson
import dev.launchpad.android.data.connectionName
import dev.launchpad.android.gen.Bot
import dev.launchpad.android.gen.CreatedHook
import kotlinx.coroutines.launch
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.net.URLEncoder

// Settings → Connections (web/src/features/settings/ConnectionsView.tsx): incoming hooks. Hook secrets are
// write-only: a new hook's secret shows once, only in this page's memory.

private fun enc(s: String) = URLEncoder.encode(s, "UTF-8").replace("+", "%20")

private fun curl(origin: String, id: String, secret: String) =
    "curl -X POST $origin/hooks/$id \\\n  -H \"Authorization: Bearer \$HF_TOKEN\" \\\n  -H \"X-Launchpad-Hook-Secret: $secret\" \\\n  -H \"Content-Type: application/json\" \\\n  -d '{\"event\": \"build_failed\", \"url\": \"https://…\"}'"

@Composable
fun ConnectionsScreen() {
    val read = rememberRead("connections", "/api/connections", ConnectionsOverview.serializer())
    val bots by Graph.repo.bots.collectAsStateWithLifecycle()
    var created by remember { mutableStateOf<CreatedHook?>(null) }
    Page("Connections", actions = { BrowserGlyph("/settings/connections") }) {
        item { Muted("How outside tools reach your agents. Home keeps these; secrets are never shown again.", Modifier.padding(16.dp)) }
        item { ReadState(read, "connections") }
        val d = read.value ?: return@Page
        item { Incoming(d, bots, created, { created = it }, read.reload) }
    }
}

@Composable
private fun Incoming(d: ConnectionsOverview, bots: List<Bot>, created: CreatedHook?, setCreated: (CreatedHook?) -> Unit, reload: () -> Unit) {
    val c = LocalLp.current
    val context = LocalContext.current
    var open by remember { mutableStateOf(false) }
    var name by remember { mutableStateOf("") }
    var target by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    fun botName(id: String) = bots.firstOrNull { it.id == id }?.settings?.name?.ifBlank { null } ?: "a removed bot"
    SettingsSection("Incoming: hooks") {
        if (created != null) Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(c.attnSoft).border(1.dp, c.attnLine, RoundedCornerShape(10.dp)).padding(10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            val example = curl(d.origin, created.hook.id, created.secret)
            Text("Copy the secret of ${created.hook.name} now: it is shown only once.", fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink)
            Text(created.secret, fontSize = Type.small, fontFamily = FontFamily.Monospace, color = c.ink)
            SmallButton("copy", "Copy secret") { copyText(context, "Secret", created.secret) }
            Text(example, Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).background(c.paper).padding(8.dp), fontSize = Type.tiny, fontFamily = FontFamily.Monospace, color = c.ink, softWrap = false)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SmallButton("copy", "Copy curl example") { copyText(context, "Example", example) }
                SmallButton(null, "Done") { setCreated(null) }
            }
        }
        if (d.hooks.isEmpty() && created == null) Muted("No incoming hook yet.")
        for (h in d.hooks) key(h.id) {
            var menu by remember { mutableStateOf(false) }
            var deleting by remember { mutableStateOf(false) }
            val url = "${d.origin}/hooks/${h.id}"
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Column(Modifier.weight(1f)) {
                        Text(h.name, fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink)
                        val n = h.count.toInt()
                        Text("→ ${botName(h.target.id)} · $n ${if (n == 1) "message" else "messages"}${h.last_at?.let { ", last ${ago(it)}" } ?: ""}", fontSize = Type.small, color = c.ink3)
                    }
                    SmallButton("copy", "Copy URL") { copyText(context, "URL", url) }
                    Box {
                        IconAction("more", "More actions for ${h.name}", { menu = true })
                        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                            DropdownMenuItem(text = { Text("Copy curl example") }, onClick = { menu = false; copyText(context, "Example", curl(d.origin, h.id, "<secret>")) })
                            h.last_session?.let { s -> DropdownMenuItem(text = { Text("Open the last session") }, onClick = { menu = false; Graph.nav.open(Links.sessionRoute(s)) }) }
                            DropdownMenuItem(text = { Text("Delete", color = c.danger) }, onClick = { menu = false; deleting = true })
                        }
                    }
                }
                Text(url, fontSize = Type.tiny, fontFamily = FontFamily.Monospace, color = c.ink2)
            }
            HorizontalDivider(color = c.line2)
            if (deleting) AlertDialog(
                onDismissRequest = { deleting = false },
                text = { Text("Deletes ${h.name}: its URL stops working.") },
                confirmButton = { Button(onClick = { deleting = false; Graph.scope.launch { if (settingsWrite { Graph.home.write("DELETE", "/api/connections/hooks/${enc(h.id)}") } != null) reload() } }) { Text("Delete") } },
                dismissButton = { TextButton(onClick = { deleting = false }) { Text("Cancel") } },
            )
        }
        if (!open) SmallButton("plus", "Create a hook") { open = true }
        else Column(Modifier.fillMaxWidth().border(1.dp, c.line2, RoundedCornerShape(10.dp)).padding(10.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(name, { name = it }, Modifier.fillMaxWidth(), label = { Text("Name") }, placeholder = { Text("Nightly CI") }, singleLine = true)
            val chosen = target ?: bots.firstOrNull()?.id
            Choice("Sends to", chosen?.let(::botName) ?: "No bot", bots.map { it.id to it.settings.name.ifBlank { it.slug } }) { target = it }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SmallButton(null, "Create hook", filled = true, enabled = !busy && name.isNotBlank() && chosen != null) {
                    val id = chosen ?: return@SmallButton
                    busy = true
                    Graph.scope.launch {
                        val r = settingsWrite { Graph.home.write("POST", "/api/connections/hooks", buildJsonObject { put("name", name); put("target", buildJsonObject { put("kind", "bot"); put("id", id) }) }) }
                        busy = false
                        if (r != null) {
                            runCatching { LpJson.decodeFromJsonElement(CreatedHook.serializer(), r) }.getOrNull()?.let(setCreated)
                            open = false; name = ""; reload()
                        }
                    }
                }
                SmallButton(null, "Cancel") { open = false }
            }
        }
    }
}

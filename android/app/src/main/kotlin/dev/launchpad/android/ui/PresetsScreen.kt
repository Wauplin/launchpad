package dev.launchpad.android.ui

import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.launchpad.android.Graph
import dev.launchpad.android.data.LpJson
import dev.launchpad.android.data.plural
import dev.launchpad.android.gen.Preset
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** `settings.set` with the whole list of presets (`PATCH /api/settings/shared {presets}`); every field is sent. */
private suspend fun savePresets(list: List<Preset>): SharedSettings {
    val body = buildJsonObject {
        put("presets", buildJsonArray {
            list.forEach { p -> add(buildJsonObject { put("id", p.id); put("label", p.label); put("text", p.text); put("bots", p.bots); put("agent", p.agent) }) }
        })
    }
    val answer = Graph.home.runAction("settings.set", input = body)
    return (answer as? JsonObject)?.let { runCatching { LpJson.decodeFromJsonElement(SharedSettings.serializer(), it) }.getOrNull() } ?: SharedSettings(list)
}

/**
 * Settings → Presets (web/src/features/settings/SettingsView.tsx `PresetsView`): instructions added to prompts, in
 * this order. A field saves when it loses focus, a toggle, a move or a delete at once; the save state shows in the bar.
 */
@Composable
fun PresetsScreen() {
    val c = LocalLp.current
    val read = rememberSharedSettings()
    var presets by remember { mutableStateOf<List<Preset>?>(null) }
    var saved by remember { mutableStateOf<List<Preset>?>(null) }
    LaunchedEffect(read.value) { read.value?.let { if (saved == null || saved == presets) { presets = it.presets; saved = it.presets } } }
    val save = remember { SaveState() }
    fun commit(next: List<Preset>) {
        presets = next
        if (next == saved) return
        Graph.scope.launch {
            save.run {
                val r = savePresets(next)
                saved = r.presets
                Graph.cache.write("presets", kotlinx.serialization.builtins.ListSerializer(Preset.serializer()), r.presets)
            }
        }
    }
    Page("Presets", actions = {
        SaveMark(save)
        SmallButton("plus", "New preset", enabled = presets != null) {
            presets?.let { commit(it + Preset(id = "preset-" + System.currentTimeMillis().toString(36), label = "new preset", text = "", bots = false, agent = true)) }
        }
        BrowserGlyph("/settings/presets")
    }) {
        val list = presets
        if (list == null) { item { ReadState(read, "presets") }; return@Page }
        item { Muted("Instructions added to prompts, in this order. Choose where each is available: messages to bots, the agent composer and steering, or both.", Modifier.padding(16.dp)) }
        if (list.isEmpty()) item { Muted("No preset yet.", Modifier.padding(horizontal = 16.dp)) }
        items(list.size, key = { list[it].id }) { i ->
            PresetCard(
                p = list[i], first = i == 0, lastOne = i == list.size - 1,
                onEdit = { p -> presets = presets?.mapIndexed { j, x -> if (j == i) p else x } },
                onBlur = { presets?.let(::commit) },
                onToggle = { p -> presets?.let { all -> commit(all.mapIndexed { j, x -> if (j == i) p else x }) } },
                onMove = { d ->
                    presets?.let { all ->
                        val j = i + d
                        if (j in all.indices) commit(all.toMutableList().also { m -> val t = m[i]; m[i] = m[j]; m[j] = t })
                    }
                },
                onDelete = { presets?.let { all -> commit(all.filterIndexed { j, _ -> j != i }) } },
            )
        }
        item { if (list.isNotEmpty()) Muted(plural(list.size, "preset") + " · saved to Home's config.toml, so agents on every runner get them.", Modifier.padding(16.dp)) }
    }
}

@Composable
private fun PresetCard(p: Preset, first: Boolean, lastOne: Boolean, onEdit: (Preset) -> Unit, onBlur: () -> Unit, onToggle: (Preset) -> Unit, onMove: (Int) -> Unit, onDelete: () -> Unit) {
    val c = LocalLp.current
    var menu by remember { mutableStateOf(false) }
    var asking by remember { mutableStateOf(false) }
    var nameFocus by remember { mutableStateOf(false) }
    var textFocus by remember { mutableStateOf(false) }
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp).border(1.dp, c.line, RoundedCornerShape(10.dp)).padding(10.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            OutlinedTextField(
                p.label, { onEdit(p.copy(label = it)) },
                Modifier.weight(1f).onFocusChanged { f -> if (nameFocus && !f.isFocused) onBlur(); nameFocus = f.isFocused },
                label = { Text("Preset name") }, singleLine = true,
                textStyle = androidx.compose.ui.text.TextStyle(fontWeight = FontWeight.SemiBold, fontSize = Type.body),
            )
            Box {
                IconAction("more", "More actions for ${p.label.ifBlank { "this preset" }}", { menu = true })
                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                    if (!first) DropdownMenuItem(text = { Text("Move up") }, onClick = { menu = false; onMove(-1) })
                    if (!lastOne) DropdownMenuItem(text = { Text("Move down") }, onClick = { menu = false; onMove(1) })
                    DropdownMenuItem(text = { Text("Delete", color = c.danger) }, onClick = { menu = false; asking = true })
                }
            }
        }
        OutlinedTextField(
            p.text, { onEdit(p.copy(text = it)) },
            Modifier.fillMaxWidth().onFocusChanged { f -> if (textFocus && !f.isFocused) onBlur(); textFocus = f.isFocused },
            label = { Text("Preset text") }, placeholder = { Text("The sentence added to the prompt") }, minLines = 2,
        )
        CheckRow("Bots", p.bots) { onToggle(p.copy(bots = it)) }
        CheckRow("Agent composer / steering", p.agent) { onToggle(p.copy(agent = it)) }
    }
    if (asking) AlertDialog(
        onDismissRequest = { asking = false },
        text = { Text("Delete this preset?") },
        confirmButton = { Button(onClick = { asking = false; onDelete() }) { Text("Delete") } },
        dismissButton = { TextButton(onClick = { asking = false }) { Text("Cancel") } },
    )
}

/** A checkbox with its label, one 44 dp target. */
@Composable
fun CheckRow(label: String, checked: Boolean, enabled: Boolean = true, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 44.dp).clickable(enabled = enabled, role = Role.Checkbox) { onChange(!checked) },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(checked = checked, onCheckedChange = null, enabled = enabled)
        Text(label, Modifier.padding(start = 8.dp), fontSize = Type.body, color = LocalLp.current.ink)
    }
}

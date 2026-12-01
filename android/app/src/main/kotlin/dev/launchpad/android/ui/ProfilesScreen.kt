package dev.launchpad.android.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.launchpad.android.Graph
import dev.launchpad.android.gen.HarnessDefaults
import dev.launchpad.android.gen.Profile
import kotlinx.coroutines.launch
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.net.URLEncoder

// Settings → Profiles (web/src/features/settings/ProfilesView.tsx): each profile with its harness, billing and
// defaults. The phone changes a profile's default model and effort (`profile.set`); a new profile, its environment,
// login, billing, limits and model list are edited in the browser (they hold credentials or many fields).

private fun enc(s: String) = URLEncoder.encode(s, "UTF-8").replace("+", "%20")

private fun billingLabel(b: String) = when (b) { "subscription" -> "Subscription"; "pay_as_you_go" -> "Pay as you go"; else -> b }

@Composable
fun ProfilesScreen() {
    val context = LocalContext.current
    val config = rememberConfigProfiles()
    val harnesses = rememberHarnesses()
    Page("Profiles", actions = { BrowserGlyph("/settings/profiles") }) {
        item { Muted("Each profile is one way to run an agent: a harness, what pays for it, and defaults. The default model and effort change here; new profiles, environment, logins, billing and limits are edited in the browser (↗).", Modifier.padding(16.dp)) }
        item { ReadState(config, "profiles") }
        config.value?.error?.let { e -> item { Banner("config.toml has an error, the previous settings are in use: $e") } }
        val list = config.value?.config?.profiles ?: return@Page
        if (list.isEmpty()) item { EmptyState("agents", "No profile yet: add one in the browser.") }
        items(list.size, key = { list[it].id }) { i ->
            val p = list[i]
            ProfileRow(p, harnesses.firstOrNull { it.id == p.harness }?.name ?: p.harness ?: "", config.reload)
        }
        item { PlaceRow("plus", "Add or edit a profile ↗") { openInBrowser(context, "/settings/profiles?ws=${enc(Graph.repo.workspaceId.value)}") } }
        item { PlaceRow("sliders", "Logins ↗") { openInBrowser(context, "/settings/profiles?ws=${enc(Graph.repo.workspaceId.value)}") } }
    }
}

@Composable
private fun ProfileRow(p: Profile, harness: String, reload: () -> Unit) {
    val c = LocalLp.current
    val defaults = quietRead("harness-defaults-${p.harness}", p.harness?.let { "/api/harness/${enc(it)}/defaults" }) { Graph.home.get(it, HarnessDefaults.serializer()) }
    val save = remember(p.id) { SaveState() }
    fun set(model: String?, effort: String?) {
        Graph.scope.launch {
            if (save.run {
                    Graph.home.runAction("profile.set", mapOf("id" to p.id), buildJsonObject { model?.let { put("model", it) }; effort?.let { put("effort", it) } })
                }) reload()
        }
    }
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(p.name.ifBlank { p.id }, fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink)
        Muted(listOfNotNull(harness.takeIf { it.isNotEmpty() }, billingLabel(p.billing).takeIf { it.isNotEmpty() }, p.login?.let { "login $it" }).joinToString(" · "))
        when {
            // A profile with its own model list (another provider): its model is chosen in the browser.
            p.models_url != null -> Muted("Default model: ${p.model ?: "none"} · its own model list: change it in the browser.")
            defaults == null -> Muted("Default model: ${p.model ?: "harness default"}${p.effort?.let { " · effort $it" } ?: ""}")
            else -> {
                val models = defaults.models
                val options = listOf<Pair<String, String>>("" to "Harness default${defaults.model?.let { " ($it)" } ?: ""}") +
                    (if (p.model != null && models.none { it.id == p.model }) listOf(p.model to p.model) else emptyList()) +
                    models.map { it.id to (it.display_name.ifBlank { it.id }) }
                Choice("Default model", options.firstOrNull { it.first == (p.model ?: "") }?.second ?: (p.model ?: "Harness default"), options) { id ->
                    // Like the web: a new model clears the effort.
                    if (id != (p.model ?: "")) set(id, "")
                }
                val model = models.firstOrNull { it.id == (p.model ?: defaults.model) }
                val efforts = model?.efforts?.takeIf { it.isNotEmpty() } ?: defaults.efforts
                if (efforts.isNotEmpty()) {
                    val eOptions = listOf("" to "Default effort") + efforts.map { it to it }
                    Choice("Default effort", p.effort ?: "Default effort", eOptions) { e -> if (e != (p.effort ?: "")) set(null, e) }
                }
            }
        }
        SaveMark(save)
    }
    HorizontalDivider(color = c.line2)
}

package dev.launchpad.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.launchpad.android.Graph
import dev.launchpad.android.data.lineOf
import dev.launchpad.android.data.statusOf
import dev.launchpad.android.data.titleOf

/** A page the phone does not draw itself (a Local PR, Files…): its name, and ↗ to its exact page in the browser. */
@Composable
fun HandoffScreen(route: Route.Browser) {
    val c = LocalLp.current
    val context = LocalContext.current
    Column(Modifier.fillMaxSize().background(c.paper)) {
        ScreenBar(route.title, onBack = { Graph.nav.back() })
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).navigationBarsPadding().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(route.title, fontSize = Type.title, fontWeight = FontWeight.SemiBold, color = c.ink)
            Muted("This opens on its exact page in the browser, signed in there.")
            Button(onClick = { openInBrowser(context, route.path) }, modifier = Modifier.fillMaxWidth().heightIn(min = 52.dp)) { Text("Open in browser ↗") }
        }
    }
}

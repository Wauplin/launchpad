package dev.launchpad.android.ui

import android.annotation.SuppressLint
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.launchpad.android.Graph
import dev.launchpad.android.data.FolioCache
import dev.launchpad.android.data.FolioDoc
import dev.launchpad.android.data.FolioDoc.Part
import dev.launchpad.android.data.FolioPosition
import dev.launchpad.android.data.LpJson
import dev.launchpad.android.gen.FolioDetail
import dev.launchpad.android.gen.FolioMark
import dev.launchpad.android.gen.FolioMarkInput
import dev.launchpad.android.gen.FolioTarget
import dev.launchpad.android.net.HomeException
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.put
import org.snakeyaml.engine.v2.api.Load
import org.snakeyaml.engine.v2.api.LoadSettings
import java.io.ByteArrayInputStream
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import dev.launchpad.android.data.Quote
import dev.launchpad.android.data.sketchPrefix
import kotlinx.coroutines.withTimeoutOrNull
import java.net.URLEncoder

// The native folio reader (web/src/features/folios/FolioReader.tsx and render.tsx): pages, Markdown, the typed
// blocks of the catalog, marks (verdicts, choices, ticks), comments with replies, Send feedback and the reading
// position, comments on selected text, Ask and Problems (FolioExtras.kt). Charts are drawn natively; Mermaid with the
// website's Mermaid in a sandboxed WebView; sketches run in a sandboxed WebView with no network whose only way out
// is the data API of their own key prefix (android/PARITY.md, decision D-SKETCH).

private fun enc(s: String) = URLEncoder.encode(s, "UTF-8").replace("+", "%20")

private val yamlLoad = ThreadLocal.withInitial { Load(LoadSettings.builder().setAllowDuplicateKeys(true).build()) }

/** A typed block's YAML, or null when it does not parse (the block then shows as code). */
fun yamlOf(body: String): Any? = runCatching { yamlLoad.get()!!.loadFromString(body) }.getOrNull()

private fun Any?.map(): Map<*, *> = this as? Map<*, *> ?: emptyMap<Any, Any>()
private fun Any?.list(): List<*> = this as? List<*> ?: emptyList<Any>()
private fun Any?.s(): String = when (this) { null -> ""; is Double -> if (this % 1.0 == 0.0) this.toLong().toString() else this.toString(); else -> toString() }
private operator fun Any?.get(key: String): Any? = (this as? Map<*, *>)?.get(key)

private fun outlineItems(items: List<kotlinx.serialization.json.JsonElement>): List<FolioDoc.Item> = items.mapNotNull { e ->
    val o = e as? JsonObject ?: return@mapNotNull null
    fun str(k: String) = (o[k] as? JsonPrimitive)?.contentOrNull ?: ""
    fun int(k: String) = (o[k] as? JsonPrimitive)?.intOrNull ?: 0
    FolioDoc.Item(
        t = str("t"), line = int("line"), end = int("end").takeIf { it > 0 } ?: int("line"), level = int("level"), id = str("id"), text = str("text"),
        name = str("name"), attrs = str("attrs"), title = str("title"), lang = str("lang"), info = str("info"), depth = int("depth"),
        closed = (o["closed"] as? JsonPrimitive)?.contentOrNull != "false",
    )
}

/** What a page of the reader needs from its folio: marks by target, and how to make one. */
private class FolioCtx(
    val ws: String, val slug: String, val page: String, val rev: Int, val marks: List<FolioMark>, val write: (FolioMarkInput) -> Unit, val comment: (String, String?) -> Unit,
    /** Long-press on a Markdown part: its text and the target a comment on a quote of it hangs on. */
    val select: (String, String?) -> Unit = { _, _ -> },
    /** The target of each Markdown part: the closest block id, else the heading before it. */
    val sectionOf: Map<Part, String?> = emptyMap(),
) {
    /** The owner's current verdict, choice or tick on a target. */
    fun value(kind: String, target: String): String? = marks.filter { it.kind == kind && it.target == target && it.author.kind == "owner" }.maxByOrNull { it.updated_at }?.value
    fun comments(target: String): Int = marks.count { it.kind == "comment" && it.target == target && it.resolved_at == null }
    fun raw(path: String) = "/api/folios/${enc(ws)}/${enc(slug)}/raw/${path.split('/').joinToString("/") { enc(it) }}?rev=$rev"
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FolioScreen(route: Route.FolioReader) {
    val c = LocalLp.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val ws by Graph.repo.workspaceId.collectAsStateWithLifecycle()
    val slug = route.slug
    val key = "folio-$ws-$slug"
    var detail by remember(key) { mutableStateOf(Graph.cache.read(key, FolioDetail.serializer())) }
    var error by remember(key) { mutableStateOf<String?>(null) }
    var fresh by remember(key) { mutableStateOf(false) }
    var nonce by remember { mutableIntStateOf(0) }
    val ticks by Graph.repo.ticks.collectAsStateWithLifecycle()
    val saved = remember(key) { FolioCache.position(ws, slug) }
    var page by rememberSaveable(key) { mutableStateOf(route.page ?: saved.page) }
    var comments by remember { mutableStateOf(false) }
    var sending by remember { mutableStateOf(false) }
    var commenting by remember { mutableStateOf<Pair<String, String?>?>(null) }
    var menu by remember { mutableStateOf(false) }
    // Selected text (long-press on a paragraph), a comment on a quote of it, Ask and Problems.
    var selecting by remember { mutableStateOf<Pair<String, String?>?>(null) }
    var quoting by remember { mutableStateOf<Pair<String?, Quote>?>(null) }
    var asking by remember { mutableStateOf<Pair<String?, String?>?>(null) }
    var problems by remember { mutableStateOf(false) }

    LaunchedEffect(key, nonce, ticks["folios"]) {
        try {
            val d = Graph.home.get("/api/folios/${enc(ws)}/${enc(slug)}", FolioDetail.serializer())
            detail = d; error = null; fresh = true
            Graph.cache.write(key, FolioDetail.serializer(), d)
        } catch (e: HomeException) { error = e.message }
    }
    val reload: () -> Unit = { nonce++ }
    val d = detail
    val pages = d?.pages.orEmpty()
    val current = pages.firstOrNull { it.path == page } ?: pages.firstOrNull()
    val rev = d?.rev?.toInt() ?: 0
    val unsent = d?.marks.orEmpty().count { it.author.kind == "owner" && it.kind != "reply" && it.sent_at == null }
    val open = d?.marks.orEmpty().count { it.kind == "comment" && it.resolved_at == null }

    fun write(input: FolioMarkInput) {
        scope.launch {
            try {
                Graph.home.runAction("folio.mark", mapOf("workspace" to ws, "slug" to slug), LpJson.encodeToJsonElement(FolioMarkInput.serializer(), input) as JsonObject)
                reload()
            } catch (e: HomeException) {
                Graph.toast(if (e.uncertain) "No answer from Home: check the folio before marking again" else "Not saved: ${e.message}")
            }
        }
    }
    val parts = remember(current?.path, current?.text, rev) {
        current?.let { FolioDoc.parse(it.text, outlineItems(it.outline.items), it.outline.front?.end?.toInt()) } ?: emptyList()
    }
    val ctx = remember(d, current?.path, parts) {
        FolioCtx(ws, slug, current?.path ?: "index.md", rev, d?.marks.orEmpty(), ::write, { target, quote -> commenting = target to quote }, { text, target -> selecting = text to target }, sectionsOf(parts))
    }
    val list = rememberLazyListState()
    // Reopens where the owner stopped, once per opening: the heading at the top, kept per folio (an id survives new revs).
    var restored by remember(key) { mutableStateOf(false) }
    LaunchedEffect(parts) {
        if (restored || parts.isEmpty()) return@LaunchedEffect
        restored = true
        val anchor = if (page == saved.page || saved.page == null) saved.anchor else null
        val i = anchor?.let { a -> parts.indexOfFirst { it is Part.Heading && it.id == a } } ?: -1
        if (i >= 0) list.scrollToItem(i)
    }
    // A comment to jump to once its page is shown.
    var jumpTo by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(parts, jumpTo) {
        val target = jumpTo ?: return@LaunchedEffect
        val i = parts.indexOfFirst { p -> targetOf(p) == target }
        jumpTo = null
        if (i >= 0) list.animateScrollToItem(i)
    }
    LaunchedEffect(parts, list) {
        snapshotFlow { list.firstVisibleItemIndex }.distinctUntilChanged().collect { first ->
            val heading = parts.take(first.coerceAtLeast(0) + 1).lastOrNull { it is Part.Heading } as? Part.Heading
            if (current != null) FolioCache.setPosition(ws, slug, FolioPosition(current.path, heading?.id, rev))
        }
    }

    Column(Modifier.fillMaxSize().background(c.paper)) {
        ScreenBar(d?.folio?.title ?: route.title.ifBlank { slug }, onBack = { Graph.nav.back() }) {
            Box {
                IconAction("comment", "Comments ($open open)", { comments = true })
                if (open > 0) CountPill(open, modifier = Modifier.align(Alignment.TopEnd))
            }
            Box {
                IconAction("more", "Actions", { menu = true })
                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                    DropdownMenuItem(text = { Text("Ask") }, onClick = { menu = false; asking = null to null })
                    if (d?.problems?.isNotEmpty() == true) DropdownMenuItem(text = { Text("Problems (${d.problems.size})") }, onClick = { menu = false; problems = true })
                    DropdownMenuItem(text = { Text("Launch") }, onClick = { menu = false; Graph.nav.open(Route.Composer(text = "Folio: /folios/$slug" + (current?.path?.let { "?page=$it" } ?: ""))) })
                    DropdownMenuItem(text = { Text("Refresh") }, onClick = { menu = false; reload() })
                    DropdownMenuItem(text = { Text("Versions, share, archive ↗") }, onClick = { menu = false; openInBrowser(context, webPath(route, ws)) })
                }
            }
        }
        val meta = listOfNotNull(d?.folio?.kind, d?.folio?.status, if (rev > 0) "rev $rev" else null, d?.folio?.updated_at?.let { ago(it) }).joinToString(" · ")
        if (meta.isNotEmpty()) Text(meta, Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp), fontSize = Type.small, color = c.ink3)
        if (error != null) Banner(if (d == null) "Could not load the folio: $error" else "Showing the saved copy (rev $rev): $error", "Retry") { reload() }
        else if (!fresh && d != null) Muted("Saved copy · refreshing…", Modifier.padding(horizontal = 12.dp))
        if (pages.size > 1) Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            for (p in pages) FilterChip(selected = p.path == current?.path, onClick = { page = p.path; scope.launch { list.scrollToItem(0) } }, label = { Text(p.title, fontSize = Type.small, maxLines = 1) })
        }
        HorizontalDivider(color = c.line2)
        val handler: (String) -> Boolean = handler@{ url ->
            // A link to another page of this folio (`jobs.md`, `jobs.md#anchor`) or an anchor of this page.
            if (url.contains(":")) {
                val origin = Graph.store.link.value.origin
                val m = Regex("^${Regex.escape(origin)}/folios/([^/?#]+)").find(url)
                if (m != null) { Graph.nav.open(Route.FolioReader(m.groupValues[1])); return@handler true }
                return@handler false
            }
            val path = url.substringBefore('#')
            val anchor = url.substringAfter('#', "")
            if (path.isNotEmpty() && pages.any { it.path == path }) page = path
            if (anchor.isNotEmpty()) scope.launch {
                kotlinx.coroutines.delay(50)
                val i = parts.indexOfFirst { it is Part.Heading && it.id == anchor }
                if (i >= 0) list.animateScrollToItem(i)
            }
            true
        }
        androidx.compose.runtime.CompositionLocalProvider(LocalLinkHandler provides handler, LocalImageBase provides { p -> ctx.raw(p) }) {
            LazyColumn(Modifier.weight(1f).fillMaxWidth(), state = list, contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 24.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (d == null && error == null) item { Muted("Loading the folio…") }
                itemsIndexed(parts) { _, part -> PartView(part, ctx) }
            }
        }
        if (d != null) Column(Modifier.background(c.chrome).navigationBarsPadding()) {
            HorizontalDivider(color = c.line2)
            Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(if (unsent > 0) "$unsent mark${if (unsent == 1) "" else "s"} saved on Home, not sent" else "Nothing unsent", Modifier.weight(1f), fontSize = Type.small, color = if (unsent > 0) c.attn else c.ink3)
                SmallButton("send", "Send feedback", filled = unsent > 0) { sending = true }
            }
        }
    }
    commenting?.let { (target, quote) ->
        CommentDialog(quote, { commenting = null }) { text -> write(FolioMarkInput(kind = "comment", page = ctx.page, target = target, quote = quote, text = text)) }
    }
    if (comments && d != null) ModalBottomSheet(onDismissRequest = { comments = false }, containerColor = c.paper) {
        CommentsPanel(d, ws, slug, reload) { m ->
            comments = false
            m.page?.let { page = it }
            jumpTo = m.target
        }
    }
    if (sending && d != null) ModalBottomSheet(onDismissRequest = { sending = false }, containerColor = c.paper) {
        SendPanel(ws, slug, unsent) { sending = false; reload() }
    }
    selecting?.let { (text, target) ->
        ModalBottomSheet(onDismissRequest = { selecting = null }, containerColor = c.paper) {
            SelectTextPanel(text, onComment = { q -> selecting = null; quoting = target to q }, onAsk = { q -> selecting = null; asking = target to q.quote })
        }
    }
    quoting?.let { (target, q) ->
        ModalBottomSheet(onDismissRequest = { quoting = null }, containerColor = c.paper) {
            CommentEditor(target, q.quote, onCancel = { quoting = null }) { text ->
                quoting = null
                write(FolioMarkInput(kind = "comment", page = ctx.page, target = target?.takeIf { it.isNotEmpty() }, quote = q.quote, prefix = q.prefix, suffix = q.suffix, text = text))
            }
        }
    }
    asking?.let { (section, quote) ->
        if (d != null) ModalBottomSheet(onDismissRequest = { asking = null }, containerColor = c.paper) {
            AskPanel(ws, slug, d.folio.title, rev, current?.path, section, quote) { asking = null }
        }
    }
    if (problems && d != null) ModalBottomSheet(onDismissRequest = { problems = false }, containerColor = c.paper) {
        ProblemsPanel(d, ws, slug) { problems = false }
    }
}

/** The target of every Markdown part of a page: the closest block id around it, else the last heading before it. */
private fun sectionsOf(parts: List<Part>): Map<Part, String?> {
    val out = java.util.IdentityHashMap<Part, String?>()
    var heading: String? = null
    fun walk(list: List<Part>, block: String?) {
        for (p in list) when (p) {
            is Part.Heading -> heading = p.id.ifEmpty { heading }
            is Part.Markdown -> out[p] = block ?: heading
            is Part.Container -> walk(p.parts, p.attrs["id"] ?: block)
            is Part.Fence -> {}
        }
    }
    walk(parts, null)
    return out
}

/** A long press that leaves taps (links) and scrolls alone. */
private fun Modifier.onLongPress(action: () -> Unit): Modifier = pointerInput(action) {
    awaitEachGesture {
        val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
        var ended = false
        val held = withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) {
            while (true) {
                val e = awaitPointerEvent(PointerEventPass.Initial)
                val ch = e.changes.firstOrNull { it.id == down.id } ?: break
                if (!ch.pressed || (ch.position - down.position).getDistance() > viewConfiguration.touchSlop) { ended = true; break }
            }
        }
        if (held == null && !ended) {
            action()
            // The lift that ends a long press is not a tap: a link under the finger stays closed.
            while (true) {
                val e = awaitPointerEvent(PointerEventPass.Initial)
                e.changes.forEach { it.consume() }
                if (e.changes.none { it.pressed }) break
            }
        }
    }
}

/** The id a part's marks hang on. */
private fun targetOf(p: Part): String? = when (p) {
    is Part.Heading -> p.id
    is Part.Container -> p.attrs["id"]
    is Part.Fence -> yamlOf(p.body)["id"]?.s()
    else -> null
}

@Composable
private fun CommentDialog(quote: String?, onClose: () -> Unit, onSave: (String) -> Unit) {
    var text by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text("Comment") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                quote?.let { Muted("“${it.take(200)}”") }
                OutlinedTextField(text, { text = it }, Modifier.fillMaxWidth().heightIn(min = 100.dp), placeholder = { Text("Saved on Home; sent with Send feedback") })
            }
        },
        confirmButton = { Button(onClick = { onClose(); onSave(text.trim()) }, enabled = text.isNotBlank()) { Text("Save") } },
        dismissButton = { TextButton(onClick = onClose) { Text("Cancel") } },
    )
}

/** A small "comment here" button, with the open comments of its target. */
@Composable
private fun CommentButton(ctx: FolioCtx, target: String, quote: String? = null) {
    val n = ctx.comments(target)
    Box {
        IconAction("comment", if (n > 0) "Comment ($n open)" else "Comment", { ctx.comment(target, quote) }, color = if (n > 0) LocalLp.current.tealInk else LocalLp.current.ink3)
        if (n > 0) CountPill(n, modifier = Modifier.align(Alignment.TopEnd))
    }
}

@Composable
private fun PartView(part: Part, ctx: FolioCtx) {
    val c = LocalLp.current
    when (part) {
        is Part.Markdown -> Box(Modifier.onLongPress { ctx.select(plainText(part.text), ctx.sectionOf[part]) }) { Markdown(part.text) }
        is Part.Heading -> Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                part.text, Modifier.weight(1f).padding(top = if (part.level <= 2) 8.dp else 4.dp).semantics { heading() },
                fontSize = when (part.level) { 1 -> Type.big; 2 -> Type.title; else -> Type.body }, fontWeight = FontWeight.SemiBold, color = c.ink,
            )
            if (part.id.isNotEmpty()) CommentButton(ctx, part.id, part.text)
        }
        is Part.Container -> ContainerView(part, ctx)
        is Part.Fence -> FenceView(part, ctx)
    }
}

@Composable
private fun Parts(parts: List<Part>, ctx: FolioCtx) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) { for (p in parts) PartView(p, ctx) }
}

@Composable
private fun ContainerView(part: Part.Container, ctx: FolioCtx) {
    val c = LocalLp.current
    when (part.name) {
        "callout" -> {
            val (bg, line) = when (part.attrs["tone"]) {
                "verdict" -> c.tealSoft to c.teal
                "warn", "risk" -> c.attnSoft to c.attnLine
                "info", "note" -> c.workSoft to c.work
                else -> c.sunk to c.line
            }
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(bg).border(1.dp, line, RoundedCornerShape(10.dp)).padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                if (part.title.isNotBlank()) Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(part.title, Modifier.weight(1f), fontWeight = FontWeight.SemiBold, fontSize = Type.body, color = c.ink)
                    part.attrs["id"]?.let { CommentButton(ctx, it, part.title) }
                }
                Parts(part.parts, ctx)
            }
        }
        "hero" -> Column(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
            androidx.compose.runtime.CompositionLocalProvider(androidx.compose.material3.LocalTextStyle provides androidx.compose.material3.LocalTextStyle.current.copy(fontSize = Type.title)) { Parts(part.parts, ctx) }
        }
        "details" -> {
            var open by rememberSaveable(part.line) { mutableStateOf("open" in part.attrs) }
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).border(1.dp, c.line2, RoundedCornerShape(10.dp))) {
                Row(Modifier.fillMaxWidth().clickable(role = Role.Button) { open = !open }.heightIn(min = 44.dp).padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    LpIcon("chev", Modifier.rotate(if (open) 0f else -90f), size = 12.dp)
                    Text(part.title.ifBlank { "Details" }, fontWeight = FontWeight.SemiBold, fontSize = Type.body, color = c.ink)
                }
                if (open) Column(Modifier.padding(start = 12.dp, end = 12.dp, bottom = 12.dp)) { Parts(part.parts, ctx) }
            }
        }
        "tabs" -> {
            val sections = FolioDoc.sections(part.parts)
            var tab by rememberSaveable(part.line) { mutableIntStateOf(0) }
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    sections.forEachIndexed { i, (h, _) -> FilterChip(selected = i == tab, onClick = { tab = i }, label = { Text(h?.text ?: "—", fontSize = Type.small) }) }
                }
                sections.getOrNull(tab)?.let { Parts(it.second, ctx) }
            }
        }
        "cards", "columns", "scope" -> Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (part.title.isNotBlank()) Text(part.title, fontWeight = FontWeight.SemiBold, fontSize = Type.body, color = c.ink)
            for ((h, body) in FolioDoc.sections(part.parts)) {
                val tone = when { part.name != "scope" -> c.line2; h?.text.equals("in", true) -> c.ok; else -> c.danger }
                Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).border(1.dp, tone, RoundedCornerShape(10.dp)).padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (h != null) Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(h.text, Modifier.weight(1f), fontWeight = FontWeight.SemiBold, fontSize = Type.body, color = c.ink)
                        if (h.id.isNotEmpty()) CommentButton(ctx, h.id, h.text)
                    }
                    Parts(body, ctx)
                }
            }
        }
        else -> Parts(part.parts, ctx)
    }
}

// ------------------------------------------------------------------------------------------------ typed blocks

@Composable
private fun FenceView(part: Part.Fence, ctx: FolioCtx) {
    val y = if (part.lang in TYPED) yamlOf(part.body) else null
    when {
        part.lang == "mermaid" -> MermaidDiagram(part.body)
        part.lang !in TYPED || y == null -> CodeBlock(part.body)
        else -> when (part.lang) {
            "roadmap" -> Roadmap(y, ctx)
            "findings" -> Findings(y, ctx)
            "decision" -> Decision(y, ctx, y["options"].list(), y["question"].s(), y["why"].s())
            "options" -> Decision(y, ctx, y["items"].list(), y["question"].s(), "")
            "decisions" -> Grid(listOf("Question", "Decision", "Effect"), y["rows"].list().map { r -> listOf(r["question"].s(), r["decision"].s(), r["effect"].s()) }, null)
            "status" -> StatusTiles(y)
            "timeline" -> Steps(y["items"].list().map { it["date"].s() to (it["title"].s() + it["text"].s().let { t -> if (t.isNotEmpty()) "\n$t" else "" }) })
            "steps" -> Steps(y["items"].list().mapIndexed { i, it -> "${i + 1}" to (it["title"].s() + it["text"].s().let { t -> if (t.isNotEmpty()) "\n$t" else "" }) })
            "checklist" -> Checklist(y, ctx)
            "metrics" -> Metrics(y)
            "table" -> TableView(y, ctx)
            "prompt" -> PromptBlock(y)
            "sketch" -> SketchView(y, ctx)
            "chart" -> ChartView(y, ctx)
            "sources" -> Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Heading("Sources")
                for (s in y["items"].list()) Markdown("- [${s["title"].s().ifEmpty { s["url"].s() }}](${s["url"].s()})" + s["text"].s().let { if (it.isNotEmpty()) " — $it" else "" })
            }
            else -> CodeBlock(part.body)
        }
    }
}

private val TYPED = setOf("roadmap", "findings", "decision", "options", "decisions", "status", "timeline", "steps", "checklist", "metrics", "table", "prompt", "sketch", "chart", "sources")
private val VERDICTS = listOf("do" to "Do", "later" to "Later", "wont" to "Won't", "discuss" to "Discuss")

/** Do · Later · Won't · Discuss on an item; the agent's advice is outlined, the owner's verdict filled. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun VerdictRow(ctx: FolioCtx, id: String, advice: String?) {
    val c = LocalLp.current
    val mine = ctx.value("verdict", id)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        for ((v, label) in VERDICTS) FilterChip(
            selected = mine == v,
            onClick = { ctx.write(FolioMarkInput(kind = "verdict", page = ctx.page, target = id, value = if (mine == v) "" else v)) },
            label = { Text(if (advice == v && mine == null) "$label ·" else label, fontSize = Type.small) },
            modifier = Modifier.heightIn(min = 40.dp),
        )
        CommentButton(ctx, id)
        if (advice != null && advice.isNotEmpty()) Text("advice: $advice", fontSize = Type.tiny, color = c.ink3)
    }
}

@Composable
private fun ItemCard(title: String, meta: String, text: String, content: @Composable () -> Unit) {
    val c = LocalLp.current
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).border(1.dp, c.line2, RoundedCornerShape(10.dp)).padding(10.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(title, fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink)
        if (meta.isNotBlank()) Text(meta, fontSize = Type.tiny, color = c.ink3)
        if (text.isNotBlank()) Markdown(text)
        content()
    }
}

@Composable
private fun Roadmap(y: Any?, ctx: FolioCtx) {
    val c = LocalLp.current
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        for (w in y["waves"].list()) {
            Text(listOf(w["title"].s(), w["size"].s()).filter { it.isNotEmpty() }.joinToString(" · "), fontSize = Type.body, fontWeight = FontWeight.Bold, color = c.tealInk)
            if (w["text"].s().isNotEmpty()) Markdown(w["text"].s())
            for (it in w["items"].list()) {
                val id = it["id"].s()
                ItemCard(it["title"].s(), listOfNotNull(id, it["size"].s().ifEmpty { null }, it["status"].s().ifEmpty { null }, it["deps"].list().takeIf { d -> d.isNotEmpty() }?.joinToString(", ", "after ") { d -> d.s() }).joinToString(" · "), it["text"].s()) {
                    if (id.isNotEmpty()) VerdictRow(ctx, id, it["advice"].s().ifEmpty { null })
                }
            }
        }
    }
}

@Composable
private fun Findings(y: Any?, ctx: FolioCtx) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        for (it in y["items"].list()) {
            val id = it["id"].s()
            ItemCard(it["title"].s(), listOf(id, it["severity"].s(), it["where"].s()).filter { s -> s.isNotEmpty() }.joinToString(" · "), it["text"].s() + it["fix"].s().let { f -> if (f.isNotEmpty()) "\n\n**Fix:** $f" else "" }) {
                if (id.isNotEmpty()) VerdictRow(ctx, id, it["advice"].s().ifEmpty { null })
            }
        }
    }
}

@Composable
private fun Decision(y: Any?, ctx: FolioCtx, options: List<*>, question: String, why: String) {
    val c = LocalLp.current
    val id = y["id"].s()
    val mine = ctx.value("choice", id)
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).border(1.dp, c.line, RoundedCornerShape(10.dp)).padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(question, Modifier.weight(1f), fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink)
            if (id.isNotEmpty()) CommentButton(ctx, id, question)
        }
        if (why.isNotEmpty()) Markdown(why)
        for (o in options) {
            val oid = o["id"].s()
            val on = mine == oid
            Column(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).border(1.dp, if (on) c.teal else c.line2, RoundedCornerShape(8.dp)).background(if (on) c.tealSoft else c.paper)
                    .clickable(enabled = id.isNotEmpty(), role = Role.RadioButton) { ctx.write(FolioMarkInput(kind = "choice", page = ctx.page, target = id, value = if (on) "" else oid)) }
                    .padding(10.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Text(o["label"].s() + if (o["recommended"] == true) "  · recommended" else "", fontSize = Type.body, fontWeight = FontWeight.Medium, color = if (on) c.tealInk else c.ink)
                if (o["text"].s().isNotEmpty()) Text(o["text"].s(), fontSize = Type.small, color = c.ink2)
                val pros = o["pros"].list().map { it.s() }
                val cons = o["cons"].list().map { it.s() }
                if (pros.isNotEmpty()) Text("+ " + pros.joinToString(" · "), fontSize = Type.small, color = c.ok)
                if (cons.isNotEmpty()) Text("− " + cons.joinToString(" · "), fontSize = Type.small, color = c.danger)
                if (o["cost"].s().isNotEmpty()) Text(o["cost"].s(), fontSize = Type.tiny, color = c.ink3)
            }
        }
    }
}

@Composable
private fun Checklist(y: Any?, ctx: FolioCtx) {
    val c = LocalLp.current
    Column {
        for (it in y["items"].list()) {
            val id = it["id"].s()
            val mine = ctx.value("check", id)
            val checked = mine?.let { v -> v == "true" } ?: (it["done"] == true)
            Row(verticalAlignment = Alignment.CenterVertically) {
                Checkbox(checked, { v -> if (id.isNotEmpty()) ctx.write(FolioMarkInput(kind = "check", page = ctx.page, target = id, value = v.toString())) }, enabled = id.isNotEmpty())
                Text(it["text"].s(), Modifier.weight(1f), fontSize = Type.body, color = c.ink)
            }
        }
    }
}

@Composable
private fun StatusTiles(y: Any?) {
    val c = LocalLp.current
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        for (t in y["tiles"].list()) {
            val tone = when (t["state"].s()) { "done", "ok", "good" -> c.ok; "warn" -> c.attn; "todo" -> c.ink3; "blocked", "risk", "bad" -> c.danger; else -> c.work }
            Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).border(1.dp, c.line2, RoundedCornerShape(8.dp)).padding(10.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Dot(tone, Modifier.padding(top = 4.dp))
                Column(Modifier.weight(1f)) {
                    Text(t["area"].s(), fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink)
                    if (t["text"].s().isNotEmpty()) Text(t["text"].s(), fontSize = Type.small, color = c.ink2)
                }
                Text(t["state"].s(), fontSize = Type.tiny, color = tone)
            }
        }
    }
}

@Composable
private fun Steps(items: List<Pair<String, String>>) {
    val c = LocalLp.current
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        for ((mark, text) in items) Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(mark, Modifier.widthIn(min = 28.dp), fontSize = Type.small, fontWeight = FontWeight.SemiBold, color = c.tealInk)
            Markdown(text, Modifier.weight(1f))
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Metrics(y: Any?) {
    val c = LocalLp.current
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        for (m in y["items"].list()) {
            val tone = when (m["tone"].s()) { "good" -> c.ok; "warn" -> c.attn; "bad" -> c.danger; else -> c.ink }
            Column(Modifier.widthIn(min = 140.dp, max = 220.dp).clip(RoundedCornerShape(10.dp)).border(1.dp, c.line2, RoundedCornerShape(10.dp)).padding(10.dp)) {
                Text(m["label"].s(), fontSize = Type.tiny, color = c.ink3)
                Text(m["value"].s(), fontSize = Type.big, fontWeight = FontWeight.Bold, color = tone)
                if (m["text"].s().isNotEmpty()) Text(m["text"].s(), fontSize = Type.small, color = c.ink2)
            }
        }
    }
}

/** A table that scrolls sideways. */
@Composable
private fun Grid(columns: List<String>, rows: List<List<String>>, caption: String?) {
    val c = LocalLp.current
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        caption?.let { Text(it, fontSize = Type.small, fontWeight = FontWeight.SemiBold, color = c.ink2) }
        Column(Modifier.horizontalScroll(rememberScrollState()).border(1.dp, c.line2, RoundedCornerShape(8.dp))) {
            val all = listOf(columns) + rows
            for ((i, r) in all.withIndex()) {
                if (i == 0 && columns.isEmpty()) continue
                Row(Modifier.background(if (i == 0) c.chrome else c.paper)) {
                    for (cell in r) Text(cell, Modifier.width(140.dp).padding(8.dp), fontSize = Type.small, fontWeight = if (i == 0) FontWeight.SemiBold else FontWeight.Normal, color = c.ink)
                }
                HorizontalDivider(color = c.line2)
            }
        }
    }
}

@Composable
private fun PromptBlock(y: Any?) {
    val c = LocalLp.current
    val context = LocalContext.current
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(y["title"].s().ifEmpty { "Prompt" }, Modifier.weight(1f), fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink)
            SmallButton("copy", "Copy") {
                context.getSystemService(android.content.ClipboardManager::class.java)?.setPrimaryClip(android.content.ClipData.newPlainText("Prompt", y["text"].s()))
                Graph.toast("Copied")
            }
        }
        CodeBlock(y["text"].s().trimEnd())
    }
}

/** A CSV file of the folio (a table's or a chart's `src`), at the rev shown, as rows of cells. */
private suspend fun csvOf(ctx: FolioCtx, src: String): List<List<String>>? =
    runCatching { Graph.home.raw("GET", "/api/folios/${enc(ctx.ws)}/${enc(ctx.slug)}/file?path=${enc(src)}&rev=${ctx.rev}") }.getOrNull()?.takeIf { it.status < 400 }
        ?.let { r -> String(r.bytes).lines().filter { it.isNotBlank() }.map { it.split(',').map { s -> s.trim().trim('"') } } }

/** A table: its rows, or a CSV file of the folio (`src`, first line the columns). */
@Composable
private fun TableView(y: Any?, ctx: FolioCtx) {
    var columns by remember(y) { mutableStateOf(y["columns"].list().map { it.s() }) }
    var rows by remember(y) { mutableStateOf(y["rows"].list().map { r -> r.list().map { it.s() } }) }
    val src = y["src"].s()
    if (src.isNotEmpty()) LaunchedEffect(src, ctx.rev) {
        csvOf(ctx, src)?.let { lines -> if (lines.isNotEmpty()) { if (columns.isEmpty()) columns = lines.first(); rows = lines.drop(1) } }
    }
    Grid(columns, rows, y["caption"].s().ifEmpty { null })
}

// ------------------------------------------------------------------------------------------------ charts

/** Bar and line charts drawn natively (rows, or a CSV file of the folio: `csv: data/x.csv`). */
@Composable
private fun ChartView(y: Any?, ctx: FolioCtx) {
    val c = LocalLp.current
    var columns by remember(y) { mutableStateOf(y["columns"].list().map { it.s() }) }
    var rows by remember(y) { mutableStateOf(y["rows"].list().map { r -> r.list() }) }
    val src = y["src"].s()
    if (src.isNotEmpty()) LaunchedEffect(src, ctx.rev) {
        csvOf(ctx, src)?.let { lines -> if (lines.isNotEmpty()) { columns = lines.first(); rows = lines.drop(1) } }
    }
    val series = columns.drop(1)
    val palette = listOf(c.teal, c.work, c.attn, c.danger, c.ok, c.ink3)
    val values = rows.map { r -> r.drop(1).map { it.s().toDoubleOrNull() ?: 0.0 } }
    val max = (values.flatten().maxOrNull() ?: 1.0).coerceAtLeast(1e-9)
    val unit = y["unit"].s()
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        y["title"].s().takeIf { it.isNotEmpty() }?.let { Text(it, fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink) }
        if (series.size > 1) Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            series.forEachIndexed { i, s -> Row(verticalAlignment = Alignment.CenterVertically) { Dot(palette[i % palette.size]); Text(" $s", fontSize = Type.tiny, color = c.ink2) } }
        }
        if (y["type"].s() == "line") {
            Canvas(Modifier.fillMaxWidth().height(160.dp).border(1.dp, c.line2, RoundedCornerShape(8.dp)).padding(8.dp)) {
                if (values.size < 2) return@Canvas
                for (si in series.indices) {
                    val path = Path()
                    values.forEachIndexed { i, v ->
                        val x = size.width * i / (values.size - 1)
                        val yv = size.height * (1 - (v.getOrElse(si) { 0.0 } / max).toFloat())
                        if (i == 0) path.moveTo(x, yv) else path.lineTo(x, yv)
                    }
                    drawPath(path, palette[si % palette.size], style = Stroke(width = 4f))
                }
                drawLine(c.line, Offset(0f, size.height), Offset(size.width, size.height))
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text(rows.firstOrNull()?.firstOrNull().s(), fontSize = Type.tiny, color = c.ink3)
                Text(rows.lastOrNull()?.firstOrNull().s(), fontSize = Type.tiny, color = c.ink3)
            }
        } else for ((i, r) in rows.withIndex()) {
            Column {
                Text(r.firstOrNull().s(), fontSize = Type.small, color = c.ink2)
                for ((si, v) in values[i].withIndex()) Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f).height(12.dp)) {
                        Box(Modifier.fillMaxWidth((v / max).toFloat().coerceIn(0.01f, 1f)).height(12.dp).clip(RoundedCornerShape(3.dp)).background(palette[si % palette.size]))
                    }
                    Text(" ${v.s()}${if (unit.isNotEmpty()) " $unit" else ""}", Modifier.widthIn(min = 64.dp), fontSize = Type.tiny, color = c.ink2)
                }
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------ sketches

private const val SKETCH_CSP = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; connect-src 'none'; form-action 'none'; base-uri 'none'; frame-src 'none'; worker-src 'none'"

/** The sketch kit of web/src/lib/folioSketch.ts (`SKETCH_KIT_CSS`). */
private const val SKETCH_KIT = """*,*::before,*::after{box-sizing:border-box}
html,body{margin:0;background:var(--color-paper);color:var(--color-ink);font:13px/1.45 var(--font-ui);}
body{padding:12px}
.lp-bar{display:flex;align-items:center;gap:8px;min-height:44px;padding:0 12px;border-bottom:1px solid var(--color-line);background:var(--color-chrome);font-weight:600}
.lp-row{display:flex;align-items:center;gap:8px;min-height:40px;padding:6px 12px;border-bottom:1px solid var(--color-line-2)}
.lp-card{border:1px solid var(--color-line);border-radius:10px;background:var(--color-paper);padding:10px 12px}
.lp-panel{border:1px solid var(--color-line);border-radius:10px;background:var(--color-chrome);padding:8px}
.lp-btn{display:inline-flex;align-items:center;gap:6px;height:28px;padding:0 10px;border:1px solid var(--color-line);border-radius:6px;background:var(--color-paper);color:var(--color-ink);font:inherit}
.lp-btn.primary{background:var(--color-teal);border-color:var(--color-teal);color:var(--color-paper)}
.lp-chip{display:inline-flex;align-items:center;gap:4px;height:24px;padding:0 8px;border:1px solid var(--color-line);border-radius:999px;font-size:12px;color:var(--color-ink-2)}
.lp-chip.on{border-color:var(--color-teal);color:var(--color-teal-ink);background:var(--color-teal-soft)}
.lp-pill{display:inline-block;padding:0 6px;border-radius:999px;font-size:11px;background:var(--color-sunk);color:var(--color-ink-2)}
.lp-pill.attn{background:var(--color-attn-soft);color:var(--color-attn)}
.lp-muted{color:var(--color-ink-3);font-size:12px}
.lp-title{font-size:15px;font-weight:600}
.lp-stack{display:grid;gap:8px}
.lp-grow{flex:1;min-width:0}
input,textarea,select{font:inherit;color:inherit;background:var(--color-paper);border:1px solid var(--color-line);border-radius:6px;padding:4px 8px}"""

private fun hex(c: Color) = "#%06x".format(c.value.toLong().shr(32).toInt() and 0xFFFFFF)

/** The sketch document: the CSP, the theme's values, the kit, `folio.data` over the app's bridge (its prefix only), then the sketch. */
private fun sketchDoc(html: String, c: LpColors, prefix: String): String {
    val vars = listOf("paper" to c.paper, "chrome" to c.chrome, "sunk" to c.sunk, "ink" to c.ink, "ink-2" to c.ink2, "ink-3" to c.ink3, "line" to c.line, "line-2" to c.line2, "teal" to c.teal, "teal-ink" to c.tealInk, "teal-soft" to c.tealSoft, "attn" to c.attn, "attn-soft" to c.attnSoft, "danger" to c.danger)
        .joinToString(";") { (k, v) -> "--color-$k:${hex(v)}" } + ";--font-ui:system-ui,sans-serif;--font-mono:monospace"
    val data = sketchBridgeScript(prefix)
    val head = "<meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"$SKETCH_CSP\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>:root{$vars}$SKETCH_KIT</style>$data"
    return if (Regex("<html[\\s>]", RegexOption.IGNORE_CASE).containsMatchIn(html)) "<!doctype html>$head${html.replace(Regex("<!doctype[^>]*>", RegexOption.IGNORE_CASE), "")}"
    else "<!doctype html><html><head>$head</head><body>$html</body></html>"
}

/**
 * A sketch (D-SKETCH): its HTML in a WebView that loads nothing from the network (every request is refused) and has
 * no file or content access. Its only bridge to the app is `folio.data` (SketchBridge): the folio's data API, for the
 * keys of the sketch's own prefix, checked like the web reader does.
 */
@SuppressLint("SetJavaScriptEnabled", "JavascriptInterface")
@Composable
private fun SketchView(y: Any?, ctx: FolioCtx) {
    val c = LocalLp.current
    val id = y["id"].s()
    var html by remember(y) { mutableStateOf(y["html"].s().ifEmpty { null }) }
    val src = y["src"].s()
    if (html == null && src.isNotEmpty()) LaunchedEffect(src) {
        runCatching { Graph.home.raw("GET", "/api/folios/${enc(ctx.ws)}/${enc(ctx.slug)}/file?path=${enc(src)}&rev=${ctx.rev}") }.getOrNull()?.takeIf { it.status < 400 }?.let { html = String(it.bytes) }
    }
    val phone = y["frame"].s() != "laptop"
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(y["title"].s().ifEmpty { "Sketch" }, Modifier.weight(1f), fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink)
            if (id.isNotEmpty()) CommentButton(ctx, id, y["title"].s())
        }
        val prefix = sketchPrefix(y["data"]?.s(), src.ifEmpty { null }, id.ifEmpty { null })
        val doc = html?.let { sketchDoc(it, c, prefix) }
        Box(Modifier.fillMaxWidth().height(if (phone) 480.dp else 320.dp).clip(RoundedCornerShape(12.dp)).border(1.dp, c.line, RoundedCornerShape(12.dp))) {
            if (doc == null) Muted("Loading the sketch…", Modifier.padding(12.dp))
            else AndroidView(factory = { context ->
                WebView(context).apply {
                    settings.javaScriptEnabled = true
                    settings.blockNetworkLoads = true
                    settings.allowFileAccess = false
                    settings.allowContentAccess = false
                    settings.domStorageEnabled = false
                    val self = this
                    addJavascriptInterface(SketchBridge({ self }, ctx.ws, ctx.slug, prefix, readOnly = false), "LpSketch")
                    webViewClient = object : WebViewClient() {
                        override fun shouldInterceptRequest(view: WebView?, request: WebResourceRequest?): WebResourceResponse? {
                            val scheme = request?.url?.scheme?.lowercase()
                            return if (scheme == "data" || scheme == "blob" || scheme == "about") null else WebResourceResponse("text/plain", "utf-8", 403, "Refused", emptyMap(), ByteArrayInputStream(ByteArray(0)))
                        }
                        override fun shouldOverrideUrlLoading(view: WebView?, request: WebResourceRequest?) = true
                    }
                }
            }, update = { view ->
                // Only a new document reloads the sketch (a mark elsewhere must not reset it).
                if (view.tag != doc) { view.tag = doc; view.loadDataWithBaseURL(null, doc, "text/html", "utf-8", null) }
            }, modifier = Modifier.fillMaxSize())
        }
    }
}

// ------------------------------------------------------------------------------------------------ comments and Send

/** Comments (the web's CommentsPanel): open ones first, each with its replies, Reply, Resolve, and Delete for an unsent one. */
@Composable
private fun CommentsPanel(d: FolioDetail, ws: String, slug: String, reload: () -> Unit, jump: (FolioMark) -> Unit) {
    val c = LocalLp.current
    val comments = d.marks.filter { it.kind == "comment" }.sortedWith(compareBy<FolioMark> { it.resolved_at != null }.thenByDescending { it.created_at })
    val replies = d.marks.filter { it.kind == "reply" }.groupBy { it.parent }
    var replying by remember { mutableStateOf<FolioMark?>(null) }
    val params = mapOf("workspace" to ws, "slug" to slug)
    suspend fun run(action: String, p: Map<String, String>, input: JsonObject?) {
        try { Graph.home.runAction(action, p, input); reload() } catch (e: HomeException) { Graph.toast(e.message ?: "Not saved") }
    }
    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
        Text("Comments", Modifier.padding(horizontal = 16.dp, vertical = 8.dp).semantics { heading() }, fontSize = Type.title, fontWeight = FontWeight.SemiBold, color = c.ink)
        if (comments.isEmpty()) EmptyState("comment", "No comment yet. Tap a comment button on a heading or an item, or long-press a paragraph to comment on part of its text.")
        for (m in comments) {
            HorizontalDivider(color = c.line2)
            Column(Modifier.fillMaxWidth().clickable { jump(m) }.padding(horizontal = 16.dp, vertical = 10.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(listOfNotNull(m.author.name.ifEmpty { m.author.kind }, m.page, m.target, ago(m.created_at), if (m.sent_at == null && m.author.kind == "owner") "not sent" else null, if (m.resolved_at != null) "resolved" else null).joinToString(" · "), fontSize = Type.tiny, color = c.ink3)
                m.quote?.let { Text("“${it.take(160)}”", fontSize = Type.small, color = c.ink3) }
                Text(m.text ?: "", fontSize = Type.body, color = c.ink)
                for (r in replies[m.id].orEmpty()) Column(Modifier.padding(start = 12.dp)) {
                    Text("${r.author.name.ifEmpty { r.author.kind }} · ${ago(r.created_at)}", fontSize = Type.tiny, color = c.ink3)
                    Text(r.text ?: "", fontSize = Type.small, color = c.ink2)
                }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    SmallButton(null, "Reply") { replying = m }
                    SmallButton(null, if (m.resolved_at == null) "Resolve" else "Reopen") {
                        Graph.scope.launch { run("folio.resolve", params + ("id" to m.id.toLong().toString()), if (m.resolved_at == null) buildJsonObject {} else buildJsonObject { put("open", true) }) }
                    }
                    if (m.sent_at == null && m.author.kind == "owner") SmallButton("trash", "Delete") { Graph.scope.launch { run("folio.unmark", params + ("id" to m.id.toLong().toString()), null) } }
                }
            }
        }
    }
    replying?.let { m ->
        CommentDialog(m.text, { replying = null }) { text -> Graph.scope.launch { run("folio.reply", params + ("id" to m.id.toLong().toString()), buildJsonObject { put("text", text) }) } }
    }
}

/** Send feedback (the web's Targets): a line of your own, then where: the folio's recipients, or a new chat with a bot. */
@Composable
private fun SendPanel(ws: String, slug: String, unsent: Int, done: () -> Unit) {
    val c = LocalLp.current
    val bots by Graph.repo.bots.collectAsStateWithLifecycle()
    var note by remember { mutableStateOf("") }
    var targets by remember { mutableStateOf<List<FolioTarget>?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    var newThread by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        try { targets = Graph.home.get("/api/folios/${enc(ws)}/${enc(slug)}/targets", ListSerializer(FolioTarget.serializer())) } catch (e: HomeException) { error = e.message }
    }
    fun send(body: JsonObject) {
        busy = true
        Graph.scope.launch {
            try {
                val input = buildJsonObject { body.forEach { (k, v) -> put(k, v) }; if (note.isNotBlank()) put("note", note.trim()) }
                Graph.home.runAction("folio.send-feedback", mapOf("workspace" to ws, "slug" to slug), input)
                Graph.toast("Feedback sent")
                done()
            } catch (e: HomeException) {
                Graph.toast(if (e.uncertain) "No answer from Home: check the chat before sending again" else e.message ?: "Not sent")
            } finally { busy = false }
        }
    }
    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).imePadding().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("Send feedback", fontSize = Type.title, fontWeight = FontWeight.SemiBold, color = c.ink)
        Muted("Saved on Home. Nothing is sent until you choose where: ${if (unsent > 0) "$unsent mark${if (unsent == 1) "" else "s"}" else "nothing unsent yet"}.")
        OutlinedTextField(note, { note = it }, Modifier.fillMaxWidth().heightIn(min = 64.dp), placeholder = { Text("A line of your own (optional)") })
        if (targets == null && error == null) Muted("Loading recipients…")
        error?.let { Text(it, fontSize = Type.small, color = c.danger) }
        targets.orEmpty().forEachIndexed { i, t ->
            TargetRow(t.label, t.detail, first = i == 0, enabled = !busy) {
                send(buildJsonObject { put("kind", t.kind); t.bot_id?.let { put("bot_id", it) }; t.thread_id?.let { put("thread_id", it) }; t.session_id?.let { put("session_id", it) } })
            }
        }
        if (!newThread) TargetRow("New chat…", "A bot, with the agents of this folio as context", first = false, enabled = !busy) { newThread = true }
        else {
            Muted("Start a new chat with:")
            val mine = bots.filter { it.workspace_id == ws }
            if (mine.isEmpty()) Muted("This workspace has no bot.")
            for (b in mine) TargetRow(b.settings.name.ifBlank { b.slug }, "", first = false, enabled = !busy) { send(buildJsonObject { put("kind", "new_thread"); put("bot_id", b.id) }) }
        }
    }
}

@Composable
private fun TargetRow(label: String, detail: String, first: Boolean, enabled: Boolean, onClick: () -> Unit) {
    val c = LocalLp.current
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).border(1.dp, if (first) c.teal else c.line2, RoundedCornerShape(8.dp))
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick).heightIn(min = 52.dp).padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(label, fontSize = Type.body, fontWeight = FontWeight.SemiBold, color = c.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (detail.isNotEmpty()) Text(detail, fontSize = Type.small, color = c.ink3, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (first) LpIcon("send", size = 14.dp, color = c.tealInk)
    }
}

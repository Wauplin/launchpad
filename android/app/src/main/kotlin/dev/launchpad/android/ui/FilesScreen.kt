package dev.launchpad.android.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.launchpad.android.Graph
import dev.launchpad.android.gen.CodeFile
import dev.launchpad.android.gen.CodeSources
import dev.launchpad.android.gen.FileList
import dev.launchpad.android.net.HomeException
import java.net.URLEncoder

// Files of a folder (web/src/features/code/CodeView.tsx on the phone): the source (the checkout, a worktree or a
// branch or tag), its folders and files with their Git changes, and a file's text with line numbers or its image.
// Read-only, like the website's viewer. Search and commit diffs stay in the browser (⋯).

private fun enc(s: String) = URLEncoder.encode(s, "UTF-8").replace("+", "%20")

/** The entries directly in `dir` of a flat file list: folders (with a trailing `/`) first, then files, by name. */
fun entriesOf(files: List<String>, dir: String): List<String> {
    val prefix = if (dir.isEmpty()) "" else "$dir/"
    val out = sortedSetOf<String>(compareBy<String>({ !it.endsWith("/") }, { it.lowercase() }, { it }))
    for (f in files) {
        if (!f.startsWith(prefix)) continue
        val rest = f.removePrefix(prefix)
        if (rest.isEmpty()) continue
        out += if ('/' in rest) rest.substringBefore('/') + "/" else rest
    }
    return out.toList()
}

@Composable
fun FilesScreen(route: Route.Files) {
    val c = LocalLp.current
    val context = LocalContext.current
    val workspace by Graph.repo.workspaceId.collectAsStateWithLifecycle()
    val projects by Graph.repo.projects.collectAsStateWithLifecycle()
    val project = projects.firstOrNull { it.id == route.projectId }
    var root by rememberSaveable { mutableStateOf<String?>(null) }
    var rev by rememberSaveable { mutableStateOf<String?>(null) }
    var dir by rememberSaveable { mutableStateOf("") }
    var path by rememberSaveable { mutableStateOf<String?>(null) }
    val sources = quietRead("code-sources-${route.projectId}", "/api/code/sources?project=${enc(route.projectId)}") { Graph.home.get(it, CodeSources.serializer()) }
    val source = root ?: project?.path
    fun params() = "root=${enc(source ?: "")}" + (rev?.let { "&rev=${enc(it)}" } ?: "")
    var list by remember(source, rev) { mutableStateOf<FileList?>(null) }
    var error by remember(source, rev) { mutableStateOf<String?>(null) }
    LaunchedEffect(source, rev) {
        if (source == null) return@LaunchedEffect
        try { list = Graph.home.get("/api/code/files?${params()}", FileList.serializer()) } catch (e: HomeException) { error = e.message }
    }
    BackHandler(enabled = path != null || dir.isNotEmpty()) {
        if (path != null) path = null else dir = dir.substringBeforeLast('/', "")
    }
    Column(Modifier.fillMaxSize().background(c.paper)) {
        ScreenBar(path?.substringAfterLast('/') ?: (if (dir.isEmpty()) "Files · ${project?.name ?: route.title}" else dir.substringAfterLast('/')), onBack = {
            when { path != null -> path = null; dir.isNotEmpty() -> dir = dir.substringBeforeLast('/', ""); else -> Graph.nav.back() }
        }) {
            TextButton2("↗") { openInBrowser(context, "/projects/${enc(route.projectId)}/code?ws=$workspace" + (source?.let { "&root=${enc(it)}" } ?: "") + (rev?.let { "&rev=${enc(it)}" } ?: "") + (path?.let { "&path=${enc(it)}" } ?: "")) }
        }
        val s = sources
        if (path == null && s != null && (s.worktrees.size > 1 || s.refs.isNotEmpty())) Column(Modifier.padding(horizontal = 12.dp, vertical = 6.dp)) {
            val options = s.worktrees.map { Pair<Pair<String, String?>, String>(it.path to null, if (it.main) "Checkout" + (it.branch?.let { b -> " ($b)" } ?: "") else "Worktree · ${it.branch ?: it.path.substringAfterLast('/')}") } +
                s.refs.map { Pair<Pair<String, String?>, String>((project?.path ?: "") to it.name, it.label.ifEmpty { it.name }) }
            val current = options.firstOrNull { it.first.first == source && it.first.second == rev }?.second ?: "Checkout"
            Choice("Source", current, options) { (r, v) -> root = r; rev = v; dir = ""; path = null }
        }
        HorizontalDivider(color = c.line2)
        when {
            path != null -> FileView(params(), path!!)
            error != null -> Banner("Could not list the files: $error")
            list == null -> Muted("Loading files…", Modifier.padding(16.dp))
            else -> {
                val l = list!!
                val entries = remember(l, dir) { entriesOf(l.files, dir) }
                LazyColumn(Modifier.fillMaxSize()) {
                    if (entries.isEmpty()) item { EmptyState("file", "No files here.") }
                    items(entries, key = { it }) { e ->
                        val folder = e.endsWith("/")
                        val full = (if (dir.isEmpty()) "" else "$dir/") + e.removeSuffix("/")
                        val change = if (folder) l.changes.keys.firstOrNull { it.startsWith("$full/") }?.let { "•" } else l.changes[full]
                        Row(
                            Modifier.fillMaxWidth().clickable { if (folder) dir = full else path = full }.heightIn(min = 44.dp).padding(horizontal = 12.dp),
                            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            LpIcon(if (folder) "folder" else "file", size = 16.dp)
                            Text(e.removeSuffix("/"), Modifier.weight(1f), fontSize = Type.body, color = c.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            change?.let { Text(it, fontSize = Type.small, color = c.attn) }
                        }
                        HorizontalDivider(color = c.line2)
                    }
                }
            }
        }
    }
}

@Composable
private fun TextButton2(label: String, onClick: () -> Unit) = androidx.compose.material3.TextButton(onClick = onClick) { Text(label, fontSize = Type.small) }

/** One file: its text with line numbers, its image, or why it does not show (binary, too large). */
@Composable
private fun FileView(params: String, path: String) {
    val c = LocalLp.current
    var file by remember(params, path) { mutableStateOf<CodeFile?>(null) }
    var error by remember(params, path) { mutableStateOf<String?>(null) }
    var image by remember(params, path) { mutableStateOf<android.graphics.Bitmap?>(null) }
    LaunchedEffect(params, path) {
        try {
            val f = Graph.home.get("/api/code/file?$params&path=${enc(path)}", CodeFile.serializer())
            file = f
            if (f.kind == "image") Graph.home.raw("GET", "/api/code/raw?$params&path=${enc(path)}").takeIf { it.status < 400 }?.let { r ->
                image = android.graphics.BitmapFactory.decodeByteArray(r.bytes, 0, r.bytes.size)
            }
        } catch (e: HomeException) { error = e.message }
    }
    val f = file
    when {
        error != null -> Banner("Could not open the file: $error")
        f == null -> Muted("Loading…", Modifier.padding(16.dp))
        f.kind == "image" -> image?.let { Image(it.asImageBitmap(), path, Modifier.fillMaxWidth().padding(12.dp)) } ?: Muted("Loading the image…", Modifier.padding(16.dp))
        f.kind != "text" || f.text == null -> Muted(if (f.kind == "too_large") "This file is too large to show here. Open it in the browser ↗." else "Binary file: nothing to show.", Modifier.padding(16.dp))
        else -> {
            val lines = remember(f) { f.text!!.split('\n') }
            val width = lines.size.toString().length
            Column(Modifier.fillMaxSize()) {
                Text(listOfNotNull(f.language_name, "${lines.size} lines", f.letter?.let { "changed ($it)" }).joinToString(" · "), Modifier.padding(horizontal = 12.dp, vertical = 4.dp), fontSize = Type.tiny, color = c.ink3)
                LazyColumn(Modifier.fillMaxSize().horizontalScroll(rememberScrollState())) {
                    itemsIndexed(lines) { i, line ->
                        Row(Modifier.widthIn(min = 400.dp)) {
                            Text((i + 1).toString().padStart(width), Modifier.padding(start = 8.dp, end = 10.dp), fontFamily = FontFamily.Monospace, fontSize = Type.small, color = c.ink3, softWrap = false)
                            Text(line, fontFamily = FontFamily.Monospace, fontSize = Type.small, color = c.ink, softWrap = false)
                        }
                    }
                }
            }
        }
    }
}

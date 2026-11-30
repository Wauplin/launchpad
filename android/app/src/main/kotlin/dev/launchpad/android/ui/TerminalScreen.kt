package dev.launchpad.android.ui

import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.webkit.JavascriptInterface
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.launchpad.android.Graph
import dev.launchpad.android.data.LpJson
import dev.launchpad.android.data.TerminalKeys
import dev.launchpad.android.data.closeNeedsConfirm
import dev.launchpad.android.data.closeQuestion
import dev.launchpad.android.data.folderName
import dev.launchpad.android.data.scopedTerminals
import dev.launchpad.android.data.terminalKind
import dev.launchpad.android.data.terminalName
import dev.launchpad.android.data.terminalStatus
import dev.launchpad.android.gen.FolderChoice
import dev.launchpad.android.gen.Project
import dev.launchpad.android.gen.TerminalFolders
import dev.launchpad.android.gen.TerminalInfo
import dev.launchpad.android.net.HomeException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.io.ByteArrayInputStream
import java.net.URLEncoder

private fun enc(s: String) = URLEncoder.encode(s, "UTF-8").replace("+", "%20")

private val terminalsSerializer = ListSerializer(TerminalInfo.serializer())

private fun kindIcon(t: TerminalInfo) = when (t.kind) { "tui" -> "agents"; "command" -> "play"; else -> "term" }

/** Home's error, or the uncertain answer of a write that may have reached Home. */
private fun failed(e: HomeException, what: String) =
    Graph.toast(if (e.uncertain) "No answer from Home: check $what before trying again" else e.message ?: "Not done")

// ------------------------------------------------------------------------------------------------ actions (lib.ts)

/** Opens a shell in `cwd` on `runner` (Home picks one without it) and shows it. */
private suspend fun openShell(cwd: String, runner: String?) {
    try {
        val json = Graph.home.write("POST", "/api/terminals" + (runner?.let { "?runner=${enc(it)}" } ?: ""), buildJsonObject { put("cwd", cwd) })
        val t = LpJson.decodeFromJsonElement(TerminalInfo.serializer(), json)
        t.notice?.let { Graph.toast(it) }
        Graph.nav.open(Route.Terminal(t.id, terminalName(t)))
    } catch (e: HomeException) {
        failed(e, "Terminals")
    }
}

/** Restart here: the same shell or command (Home replaces the exited one); a TUI goes through its agent. */
private suspend fun restartTerminal(t: TerminalInfo) {
    try {
        val json = if (t.kind == "tui" && t.session_id != null) {
            val next = Graph.home.write("POST", "/api/sessions/${enc(t.session_id)}/terminal")
            runCatching { Graph.home.write("DELETE", "/api/terminals/${enc(t.id)}") }
            next
        } else Graph.home.write("POST", "/api/terminals/${enc(t.id)}/restart")
        val next = LpJson.decodeFromJsonElement(TerminalInfo.serializer(), json)
        next.notice?.let { Graph.toast(it) }
        Graph.nav.replace(Route.Terminal(next.id, terminalName(next)))
    } catch (e: HomeException) {
        failed(e, "Terminals")
    }
}

/** Removes an exited terminal. */
private suspend fun removeTerminal(t: TerminalInfo): Boolean = try {
    Graph.home.write("DELETE", "/api/terminals/${enc(t.id)}")
    true
} catch (e: HomeException) {
    failed(e, "Terminals"); false
}

/** Stops a running one (its process ends; the terminal stays, exited). */
private suspend fun stopTerminal(t: TerminalInfo) {
    try { Graph.home.write("POST", "/api/terminals/${enc(t.id)}/close") } catch (e: HomeException) { failed(e, "the terminal") }
}

/**
 * The dock's close: an exited terminal is removed; idle shells stop at once; agent TUIs and running commands ask first
 * (checked against a fresh list). `removed` runs once it is gone.
 */
private suspend fun closeTerminal(t: TerminalInfo, ask: (TerminalInfo) -> Unit, removed: () -> Unit) {
    if (!t.alive) { if (removeTerminal(t)) removed(); return }
    val fresh = runCatching { Graph.home.get("/api/terminals", terminalsSerializer) }.getOrNull()?.firstOrNull { it.id == t.id } ?: t
    when {
        !fresh.alive -> if (removeTerminal(fresh)) removed()
        closeNeedsConfirm(fresh) -> ask(fresh)
        else -> stopTerminal(fresh)
    }
}

/** The stop question of the dock, with its Stop button. */
@Composable
private fun StopDialog(t: TerminalInfo, onClose: () -> Unit) {
    AlertDialog(
        onDismissRequest = onClose,
        text = { Text(closeQuestion(t)) },
        confirmButton = { Button(onClick = { onClose(); Graph.scope.launch { stopTerminal(t) } }) { Text("Stop") } },
        dismissButton = { TextButton(onClick = onClose) { Text("Cancel") } },
    )
}

/** The folder of what is on screen: the terminal shown (or the last one), else the workspace's first Git folder (`useCurrentFolder`). */
private fun currentFolder(active: TerminalInfo?, projects: List<Project>, workspace: String): Pair<String, String?>? {
    if (active != null) return active.cwd to active.runner_id
    val first = projects.filter { it.workspace_id == workspace && !it.plain }.firstOrNull() ?: return null
    return first.path to (if (first.is_temp) first.runner_id else null)
}

// ------------------------------------------------------------------------------------------------ the list

/** Terminals (web/src/features/terminals/TerminalDock.tsx as the phone's /terminals page): the workspace's terminals, New, Close all. */
@Composable
fun TerminalsScreen() {
    val c = LocalLp.current
    val workspace by Graph.repo.workspaceId.collectAsStateWithLifecycle()
    val projects by Graph.repo.projects.collectAsStateWithLifecycle()
    val list = rememberRead("terminals", "/api/terminals", terminalsSerializer, "terminals")
    val all = list.value.orEmpty()
    val shown = remember(all, workspace, projects) { scopedTerminals(all, workspace, projects) }
    val folder = currentFolder(shown.lastOrNull(), projects, workspace)
    val folderLabel = folder?.let { f -> projects.firstOrNull { it.path == f.first }?.name ?: folderName(f.first) }
    var picking by remember { mutableStateOf(false) }
    var menu by remember { mutableStateOf(false) }
    var closingAll by remember { mutableStateOf(false) }
    var confirming by remember { mutableStateOf<TerminalInfo?>(null) }
    Page("Terminals", actions = {
        SmallButton("plus", "New") { picking = true }
        Box {
            IconAction("more", "Terminal actions", { menu = true })
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                Text(
                    when (all.size) { 0 -> "No terminal is open."; 1 -> "1 terminal, in every workspace."; else -> "${all.size} terminals, in every workspace." },
                    Modifier.padding(horizontal = 16.dp, vertical = 6.dp), fontSize = Type.small, color = c.ink3,
                )
                DropdownMenuItem(text = { Text("Close all terminals") }, enabled = all.isNotEmpty(), onClick = { menu = false; closingAll = true })
            }
        }
    }) {
        item { ReadState(list, "terminals") }
        if (list.value != null && shown.isEmpty()) item {
            Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.fillMaxWidth()) {
                EmptyState("term", "No terminal open in this workspace.")
                SmallButton("plus", if (folderLabel != null) "New terminal in $folderLabel" else "New terminal", filled = true) { picking = true }
            }
        }
        items(shown.size, key = { shown[it].id }) { i ->
            val t = shown[i]
            RecordRow(
                kindIcon(t), terminalName(t), listOfNotNull(terminalKind(t), t.place, t.branch, t.cwd).joinToString(" · "), terminalStatus(t),
                attn = t.alive && (t.busy == true || t.kind != "shell"),
                onClick = { Graph.nav.open(Route.Terminal(t.id, terminalName(t))) },
            ) {
                Row(Modifier.padding(top = 4.dp)) {
                    SmallButton(null, if (t.alive) "Close" else "Remove") {
                        Graph.scope.launch { closeTerminal(t, { confirming = it }) { list.reload() } }
                    }
                }
            }
        }
    }
    if (picking) NewShellSheet(folder, onClose = { picking = false })
    confirming?.let { StopDialog(it) { confirming = null; list.reload() } }
    if (closingAll) AlertDialog(
        onDismissRequest = { closingAll = false },
        title = { Text("Close all terminals") },
        text = { Text("Stops every process and removes every tab, in every workspace.") },
        confirmButton = {
            Button(onClick = {
                closingAll = false
                Graph.scope.launch {
                    try { Graph.home.write("POST", "/api/terminals/close-all") } catch (e: HomeException) { failed(e, "Terminals") }
                    list.reload()
                }
            }) { Text("Close all") }
        },
        dismissButton = { TextButton(onClick = { closingAll = false }) { Text("Cancel") } },
    )
}

/**
 * New shell (TerminalMenu.tsx's folder menu): the default folder of what is on screen, This worktree or folder,
 * Checkout, other worktrees, then Other folder… (the workspace's folders). Home relays the shell to a runner.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun NewShellSheet(folder: Pair<String, String?>?, onClose: () -> Unit) {
    val c = LocalLp.current
    val workspace by Graph.repo.workspaceId.collectAsStateWithLifecycle()
    val projects by Graph.repo.projects.collectAsStateWithLifecycle()
    var folders by remember { mutableStateOf<TerminalFolders?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var other by remember { mutableStateOf(folder == null) }
    var busy by remember { mutableStateOf(false) }
    LaunchedEffect(folder) {
        if (folder == null) return@LaunchedEffect
        try {
            folders = Graph.home.get("/api/terminals/folders?cwd=${enc(folder.first)}" + (folder.second?.let { "&runner=${enc(it)}" } ?: ""), TerminalFolders.serializer())
        } catch (e: HomeException) { error = e.message }
    }
    fun pick(path: String, runner: String?) {
        if (busy) return
        busy = true
        Graph.scope.launch { openShell(path, runner); busy = false; onClose() }
    }
    ModalBottomSheet(onDismissRequest = onClose, containerColor = c.paper) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(bottom = 16.dp)) {
            Text("Open a shell in", Modifier.padding(horizontal = 16.dp, vertical = 8.dp), fontSize = Type.title, fontWeight = FontWeight.SemiBold, color = c.ink)
            if (!other) {
                if (folders == null && error == null) Muted("Loading folders…", Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
                error?.let { Text(it, Modifier.padding(horizontal = 16.dp), fontSize = Type.small, color = c.danger) }
                val f = folders
                f?.notice?.let { Muted(it, Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) }
                f?.current?.let { cur -> FolderRow("branch", (if (f.checkout != null) "This worktree · " else "This folder · ") + cur.label, cur.reason ?: cur.branch, cur, f.default == cur.path, busy) { pick(cur.path, f.runner_id) } }
                f?.checkout?.let { co -> FolderRow("folder", "Checkout" + (co.branch?.let { " · $it" } ?: ""), co.reason ?: f.project_name, co, f.default == co.path, busy) { pick(co.path, f.runner_id) } }
                if (f != null && f.worktrees.isNotEmpty()) Text("Other worktrees", Modifier.padding(horizontal = 16.dp, vertical = 6.dp), fontSize = Type.tiny, fontWeight = FontWeight.SemiBold, color = c.ink3)
                f?.worktrees?.forEach { w -> FolderRow("branch", w.label, w.branch, w.copy(available = true), false, busy) { pick(w.path, f.runner_id) } }
                HorizontalDivider(color = c.line2)
                FolderRow("more", "Other folder…", null, null, false, busy) { other = true }
            } else {
                val mine = projects.filter { it.workspace_id == workspace }.sortedBy { it.name.lowercase() }
                if (mine.isEmpty()) Muted("No folders in this workspace. Add one in Folders.", Modifier.padding(16.dp))
                for (p in mine) FolderRow("folder", p.name, p.path, null, false, busy) { pick(p.path, null) }
            }
        }
    }
}

@Composable
private fun FolderRow(icon: String, label: String, detail: String?, choice: FolderChoice?, default: Boolean, busy: Boolean, onClick: () -> Unit) {
    val c = LocalLp.current
    val enabled = !busy && (choice?.available ?: true)
    Row(
        Modifier.fillMaxWidth().background(if (default) c.tealSoft else c.paper).clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .heightIn(min = 52.dp).padding(horizontal = 16.dp, vertical = 6.dp).alpha(if (enabled) 1f else 0.5f),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        LpIcon(icon, size = 16.dp, color = if (default) c.tealInk else c.ink3)
        Column(Modifier.weight(1f)) {
            Text(label, fontSize = Type.body, color = if (default) c.tealInk else c.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (!detail.isNullOrBlank()) Text(detail, fontSize = Type.small, color = c.ink3, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

// ------------------------------------------------------------------------------------------------ one terminal

private const val BASE = "https://appassets.androidplatform.net"

/** The only files the emulator page may load: its own page and script, and xterm from the APK's assets. */
private val ASSETS = mapOf(
    "/terminal/index.html" to ("terminal/index.html" to "text/html"),
    "/terminal/terminal.js" to ("terminal/terminal.js" to "text/javascript"),
    "/web/xterm.js" to ("web/xterm.js" to "text/javascript"),
    "/web/xterm.css" to ("web/xterm.css" to "text/css"),
    "/web/addon-fit.js" to ("web/addon-fit.js" to "text/javascript"),
)

/** The page's one bridge: what xterm sends to the app. Calls arrive on a bridge thread and go to the main thread. */
private class TerminalBridge(private val link: TerminalLink, private val dark: Boolean) {
    private val main = Handler(Looper.getMainLooper())
    @JavascriptInterface fun config(): String = """{"dark":$dark,"fontSize":12}"""
    @JavascriptInterface fun loaded() { main.post { link.loaded() } }
    @JavascriptInterface fun input(data: String) { main.post { link.input(data) } }
    @JavascriptInterface fun binary(data: String) { main.post { link.binary(data) } }
    @JavascriptInterface fun rendered(conn: Int, epoch: Double, bytes: Int) { main.post { link.rendered(conn, epoch.toLong(), bytes) } }
    @JavascriptInterface fun fitted(rows: Int, cols: Int) { main.post { link.fitted(rows, cols) } }
    @JavascriptInterface fun mode(applicationCursor: Boolean) { main.post { link.mode(applicationCursor) } }
}

/**
 * The emulator (decision D-TERM): xterm.js in a WebView that loads only the files of [ASSETS] from the APK (every
 * other request is refused, no file or content access, no navigation) and talks to the app only through
 * [TerminalBridge]. The WebSocket is the app's ([TerminalLink]).
 */
@SuppressLint("SetJavaScriptEnabled", "JavascriptInterface")
private fun terminalWebView(context: Context, link: TerminalLink, dark: Boolean): WebView = WebView(context).apply {
    settings.javaScriptEnabled = true
    settings.allowFileAccess = false
    settings.allowContentAccess = false
    settings.domStorageEnabled = false
    settings.setGeolocationEnabled(false)
    settings.textZoom = 100
    settings.setSupportZoom(false)
    setBackgroundColor(if (dark) 0xFF0D1117.toInt() else 0xFFFFFFFF.toInt())
    isFocusable = true
    isFocusableInTouchMode = true
    addJavascriptInterface(TerminalBridge(link, dark), "LpTerm")
    webViewClient = object : WebViewClient() {
        override fun shouldInterceptRequest(view: WebView?, request: WebResourceRequest?): WebResourceResponse {
            val url = request?.url
            val asset = if (url != null && url.scheme == "https" && url.host == "appassets.androidplatform.net" && request.method == "GET") ASSETS[url.path] else null
            if (asset == null) return WebResourceResponse("text/plain", "utf-8", 403, "Refused", emptyMap(), ByteArrayInputStream(ByteArray(0)))
            return WebResourceResponse(asset.second, "utf-8", 200, "OK", mapOf("Cache-Control" to "no-store"), context.assets.open(asset.first))
        }
        override fun shouldOverrideUrlLoading(view: WebView?, request: WebResourceRequest?) = true
    }
    loadUrl("$BASE/terminal/index.html")
}

/**
 * One terminal (the phone's /terminals page with it active): its bar with kind, folder, state and connection, the
 * size banner while another device decides it, the exited banner, the emulator and the key bar above the keyboard.
 */
@Composable
fun TerminalScreen(route: Route.Terminal) {
    // A new terminal (Restart here replaces the page) gets its own emulator and socket.
    androidx.compose.runtime.key(route.id) { TerminalPage(route) }
}

@Composable
private fun TerminalPage(route: Route.Terminal) {
    val c = LocalLp.current
    val context = LocalContext.current
    val list = rememberRead("terminals", "/api/terminals", terminalsSerializer, "terminals")
    val t = list.value?.firstOrNull { it.id == route.id }
    val gone = list.value != null && !list.stale && list.error == null && t == null
    val view = remember(route.id) { arrayOfNulls<WebView>(1) }
    val link = remember(route.id) { TerminalLink(route.id) { script -> view[0]?.evaluateJavascript(script, null) } }
    link.onExit = { list.reload() }
    LifecycleStartEffect(route.id) {
        link.start()
        onStopOrDispose { link.stop() }
    }
    DisposableEffect(route.id) {
        onDispose { link.forget(); view[0] = null }
    }
    LaunchedEffect(gone) { if (gone) link.forget() }
    val alive = (t?.alive ?: true) && !link.exit.first && !gone
    var menu by remember { mutableStateOf(false) }
    var confirming by remember { mutableStateOf<TerminalInfo?>(null) }
    var busy by remember { mutableStateOf(false) }
    val title = t?.let(::terminalName) ?: route.title.ifBlank { "Terminal" }
    val state = when {
        gone -> "closed"
        link.exit.first -> "exited" + (link.exit.second?.let { " $it" } ?: "")
        t != null && !t.alive -> terminalStatus(t)
        else -> listOfNotNull(t?.let(::terminalStatus), link.conn.label.takeIf { link.conn != TermConn.Live || t == null }).joinToString(" · ")
    }
    Column(Modifier.fillMaxSize().background(c.paper)) {
        ScreenBar(title, onBack = { Graph.nav.back() }) {
            Box {
                IconAction("more", "Terminal actions", { menu = true })
                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                    DropdownMenuItem(text = { Text("Restart here") }, enabled = t != null && !alive && !gone && !busy, onClick = {
                        menu = false
                        val target = t ?: return@DropdownMenuItem
                        busy = true
                        Graph.scope.launch { restartTerminal(target); busy = false }
                    })
                    DropdownMenuItem(text = { Text(if (alive) "Close" else "Remove") }, enabled = t != null && !gone, onClick = {
                        menu = false
                        val target = t ?: return@DropdownMenuItem
                        Graph.scope.launch { closeTerminal(target, { confirming = it }) { Graph.nav.back() } }
                    })
                }
            }
        }
        Row(Modifier.fillMaxWidth().background(c.chrome).padding(horizontal = 16.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Dot(when { gone || !alive -> c.line; link.conn == TermConn.Live -> c.ok; else -> c.attn })
            Text(listOfNotNull(t?.let(::terminalKind), t?.cwd).joinToString(" · "), Modifier.weight(1f), fontSize = Type.small, color = c.ink3, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(state, fontSize = Type.small, color = if (link.conn == TermConn.Reconnecting && alive) c.attn else c.ink2, maxLines = 1)
        }
        HorizontalDivider(color = c.line2)
        if (gone) Banner("This terminal was closed.", "Back") { Graph.nav.back() }
        else if (!alive && t != null) Row(Modifier.fillMaxWidth().background(c.chrome).padding(start = 16.dp, end = 8.dp, top = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            val code = link.exit.second ?: t.exit_code?.toLong()
            LpIcon(if (code == 0L) "okcircle" else "alert", size = 14.dp, color = if (code == 0L) c.ink3 else c.danger)
            Text("Process exited" + (code?.let { " (code $it)" } ?: ""), Modifier.weight(1f), fontSize = Type.small, color = c.ink2)
            SmallButton("refresh", "Restart here", enabled = !busy) { busy = true; Graph.scope.launch { restartTerminal(t); busy = false } }
            SmallButton("x", "Remove") { Graph.scope.launch { if (removeTerminal(t)) Graph.nav.back() } }
        }
        link.shared?.let { (rows, cols) ->
            if (alive) Row(Modifier.fillMaxWidth().background(c.paper).padding(start = 16.dp, end = 8.dp, top = 2.dp, bottom = 2.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text("Sized for another device ($cols × $rows). Typing here also resizes it.", Modifier.weight(1f), fontSize = Type.small, color = c.ink2)
                SmallButton(null, "Use this size") { link.claim(); view[0]?.evaluateJavascript("lp.focus()", null) }
            }
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            AndroidView(factory = { ctx -> terminalWebView(ctx, link, c.dark).also { view[0] = it } }, modifier = Modifier.fillMaxSize(), onRelease = { it.removeJavascriptInterface("LpTerm"); it.destroy() })
        }
        KeyBar(link, alive, route.id) { script, done -> view[0]?.evaluateJavascript(script) { done?.invoke(it) } }
    }
    confirming?.let { StopDialog(it) { confirming = null; list.reload() } }
}

// ------------------------------------------------------------------------------------------------ key bar

/** One key of the bar: 44 dp, monospace, the web's `btn btn-sm min-w-11`. */
@Composable
private fun Key(label: String, description: String, enabled: Boolean = true, on: Boolean = false, icon: String? = null, rotate: Float = 0f, onClick: () -> Unit) {
    val c = LocalLp.current
    Box(
        Modifier.heightIn(min = 44.dp).widthIn(min = 44.dp).clip(RoundedCornerShape(8.dp))
            .background(if (on) c.tealSoft else c.paper).border(1.dp, if (on) c.teal else c.line, RoundedCornerShape(8.dp))
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick).alpha(if (enabled) 1f else 0.4f)
            .padding(horizontal = 10.dp).semantics { contentDescription = description },
        contentAlignment = Alignment.Center,
    ) {
        if (icon != null) LpIcon(icon, Modifier.rotate(rotate), size = 16.dp, color = if (on) c.tealInk else c.ink2)
        else Text(label, fontSize = Type.body, fontFamily = FontFamily.Monospace, color = if (on) c.tealInk else c.ink, maxLines = 1)
    }
}

/**
 * The phone key bar (web/src/mobile/TerminalsView.tsx): Tab, Esc, sticky Ctrl, arrows; Copy, Paste, Clear, ^C, ^R,
 * More (^A ^E ^U ^W ^D, Select all). Keys type into the emulator like the keyboard, so they take the PTY size too.
 */
@Composable
private fun KeyBar(link: TerminalLink, alive: Boolean, id: String, js: (String, ((String) -> Unit)?) -> Unit) {
    val c = LocalLp.current
    val context = LocalContext.current
    var more by remember(id) { mutableStateOf(false) }
    var feedback by remember(id) { mutableStateOf("") }
    LaunchedEffect(feedback) { if (feedback.isNotEmpty()) { delay(4000); feedback = "" } }
    fun type(data: String) = js("lp.input(${TerminalLink.quote(data)});lp.focus()", null)
    fun clipboard() = context.getSystemService(ClipboardManager::class.java)
    Column(Modifier.fillMaxWidth().background(c.chrome).navigationBarsPadding().imePadding()) {
        HorizontalDivider(color = c.line)
        if (feedback.isNotEmpty()) Text(feedback, Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp), fontSize = Type.small, color = c.ink2)
        val rows = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 6.dp, vertical = 3.dp)
        Row(rows, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            Key("Tab", "Tab — complete command", alive) { type(TerminalKeys.TAB) }
            Key("Esc", "Escape", alive) { type(TerminalKeys.ESC) }
            Key("Ctrl", "Ctrl applies to the next letter you type", alive, on = link.ctrl) { link.ctrl = !link.ctrl; js("lp.focus()", null) }
            for ((rotation, direction, description) in listOf(Triple(0f, 'A', "up — previous command"), Triple(180f, 'B', "down — next command"), Triple(-90f, 'D', "left"), Triple(90f, 'C', "right"))) {
                Key("", "Arrow $description", alive, icon = "up", rotate = rotation) { link.claim(); type(TerminalKeys.arrow(direction, link.applicationCursor)) }
            }
        }
        Row(rows, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            Key("Copy", "Copy selected terminal text") {
                js("lp.selection()") { result ->
                    val text = runCatching { LpJson.decodeFromString(String.serializer(), result) }.getOrNull()
                    if (text.isNullOrEmpty()) { feedback = "Select terminal text first, or use More → Select all"; return@js }
                    val ok = runCatching { clipboard()?.setPrimaryClip(ClipData.newPlainText("Terminal", text)) != null }.getOrDefault(false)
                    feedback = if (ok) "Copied terminal selection" else "Could not copy terminal selection"
                    if (alive) js("lp.focus()", null)
                }
            }
            Key("Paste", "Paste clipboard into terminal", alive) {
                val text = runCatching { clipboard()?.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString() }.getOrNull()
                if (text.isNullOrEmpty()) feedback = "Clipboard unavailable. Use your keyboard’s Paste action."
                else { link.claim(); js("lp.paste(${TerminalLink.quote(text)});lp.focus()", null) }
            }
            Key("Clear", "Clear / redraw — Ctrl+L", alive) { type(TerminalKeys.CLEAR) }
            Key("^C", "Ctrl+C — interrupt", alive) { type(TerminalKeys.CTRL_C) }
            Key("^R", "Ctrl+R — search command history", alive) { type(TerminalKeys.CTRL_R) }
            Key("More", if (more) "Fewer keys" else "More keys", on = more) { more = !more }
        }
        if (more) Row(rows, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            Key("^A", "Ctrl+A — start of line", alive) { type(TerminalKeys.CTRL_A) }
            Key("^E", "Ctrl+E — end of line", alive) { type(TerminalKeys.CTRL_E) }
            Key("^U", "Ctrl+U — delete to start of line", alive) { type(TerminalKeys.CTRL_U) }
            Key("^W", "Ctrl+W — delete previous word", alive) { type(TerminalKeys.CTRL_W) }
            Key("^D", "Ctrl+D — end of input / exit", alive) { type(TerminalKeys.CTRL_D) }
            Key("Select all", "Select all terminal output for copying") { js("lp.selectAll()", null) }
        }
    }
}

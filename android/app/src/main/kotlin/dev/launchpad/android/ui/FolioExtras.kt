package dev.launchpad.android.ui

import android.annotation.SuppressLint
import android.webkit.JavascriptInterface
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.launchpad.android.Graph
import dev.launchpad.android.data.CallBudget
import dev.launchpad.android.data.LpJson
import dev.launchpad.android.data.Quote
import dev.launchpad.android.data.quoteOf
import dev.launchpad.android.data.refuseSketchCall
import dev.launchpad.android.data.str
import dev.launchpad.android.gen.FolioDetail
import dev.launchpad.android.gen.FolioTarget
import dev.launchpad.android.net.HomeException
import kotlinx.coroutines.launch
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.put
import org.commonmark.node.AbstractVisitor
import org.commonmark.node.Code
import org.commonmark.node.HardLineBreak
import org.commonmark.node.Paragraph
import org.commonmark.node.SoftLineBreak
import org.commonmark.parser.Parser
import java.io.ByteArrayInputStream
import java.net.URLEncoder

// The folio reader's parts that go beyond rendering (web/src/features/folios/FolioReader.tsx and FolioBar.tsx):
// comments on selected text, Ask (a question to the folio's agent), Problems with Ask the author to fix, Mermaid
// diagrams drawn by the website's own Mermaid in a sandboxed WebView, and the sketches' data bridge.

private fun enc(s: String) = URLEncoder.encode(s, "UTF-8").replace("+", "%20")

/** The text a reader sees of a Markdown part (what a selection quotes): its words without the Markdown syntax. */
fun plainText(markdown: String): String {
    val out = StringBuilder()
    Parser.builder().build().parse(markdown).accept(object : AbstractVisitor() {
        override fun visit(text: org.commonmark.node.Text) { out.append(text.literal) }
        override fun visit(code: Code) { out.append(code.literal) }
        override fun visit(softLineBreak: SoftLineBreak) { out.append(' ') }
        override fun visit(hardLineBreak: HardLineBreak) { out.append('\n') }
        override fun visit(paragraph: Paragraph) { if (out.isNotEmpty()) out.append("\n\n"); visitChildren(paragraph) }
    })
    return out.toString().trim()
}

/**
 * Selected text (the web's selection toolbar): the part's text, in which the owner selects what to quote, then
 * Comment (a comment mark with the quote and its context) or Ask (a question about it).
 */
@Composable
fun SelectTextPanel(text: String, onComment: (Quote) -> Unit, onAsk: (Quote) -> Unit) {
    val c = LocalLp.current
    var value by remember(text) { mutableStateOf(TextFieldValue(text, TextRange(0, 0))) }
    val quote = quoteOf(text, value.selection.start, value.selection.end)
    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("Selected text", fontSize = Type.title, fontWeight = FontWeight.SemiBold, color = c.ink)
        Muted("Select the words to quote, then Comment or Ask.")
        // Read-only: typing changes nothing, only the selection moves.
        OutlinedTextField(value, { v -> value = v.copy(text = text, composition = null) }, Modifier.fillMaxWidth(), readOnly = true)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            SmallButton("comment", "Comment", filled = true, enabled = quote != null) { quote?.let(onComment) }
            SmallButton("send", "Ask bot", enabled = quote != null) { quote?.let(onAsk) }
        }
        if (quote == null) Muted("Select at least 3 characters.")
    }
}

/** A comment's editor with its quote (the web's draft: "Comment on {target} · “quote”"). */
@Composable
fun CommentEditor(target: String?, quote: String?, onCancel: () -> Unit, onSave: (String) -> Unit) {
    val c = LocalLp.current
    var text by remember { mutableStateOf("") }
    Column(Modifier.fillMaxWidth().imePadding().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(if (target.isNullOrEmpty()) "Comment on this page" else "Comment on $target", fontSize = Type.title, fontWeight = FontWeight.SemiBold, color = c.ink)
        quote?.let { Muted("“${it.take(200)}”") }
        OutlinedTextField(text, { text = it }, Modifier.fillMaxWidth().heightIn(min = 100.dp), placeholder = { Text("Your comment (saved on Home; sent with Send feedback)") })
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            SmallButton(null, "Cancel", onClick = onCancel)
            SmallButton(null, "Save", filled = true, enabled = text.isNotBlank()) { onSave(text.trim()) }
        }
    }
}

/** Where Ask and Ask the author to fix go (`/targets`), plus a new thread with each bot of the workspace. */
private data class AskTarget(val label: String, val body: JsonObject)

/** Opens the chat or agent Home answered an ask with (`{session_id, bot_id, thread}`). */
private fun openAnswer(answer: JsonElement) {
    val bot = answer.str("bot_id")
    val thread = answer.str("thread")
    val session = answer.str("session_id")
    when {
        !bot.isNullOrEmpty() -> Graph.nav.open(Route.Conversation(bot, thread?.takeIf { it.isNotEmpty() } ?: "main"))
        !session.isNullOrEmpty() -> Graph.nav.open(Route.Agent(session))
    }
}

/**
 * Ask (the web's AskPanel): a question about the folio (and the page, section and quote it starts from) to its
 * agent: the folio's bot thread, a session that wrote it, or a new thread with a bot. Home attaches the folio as a
 * reference. Sent once on the owner's tap; an unclear answer is never repeated.
 */
@Composable
fun AskPanel(ws: String, slug: String, title: String, rev: Int, page: String?, section: String?, quote: String?, onDone: () -> Unit) {
    val c = LocalLp.current
    val bots by Graph.repo.bots.collectAsStateWithLifecycle()
    var text by remember { mutableStateOf("") }
    var targets by remember { mutableStateOf<List<FolioTarget>?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var picked by remember { mutableIntStateOf(0) }
    var busy by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        try { targets = Graph.home.get("/api/folios/${enc(ws)}/${enc(slug)}/targets", ListSerializer(FolioTarget.serializer())) } catch (e: HomeException) { error = e.message }
    }
    val options = targets.orEmpty().map { t ->
        AskTarget("${t.label} · ${t.detail}".trimEnd(' ', '·'), buildJsonObject { put("kind", t.kind); t.bot_id?.let { put("bot_id", it) }; t.thread_id?.let { put("thread_id", it) }; t.session_id?.let { put("session_id", it) } })
    } + bots.filter { it.workspace_id == ws }.map { b ->
        AskTarget("New thread of ${b.settings.name.ifBlank { b.slug }} · with the agents of this folio as context", buildJsonObject { put("kind", "new_thread"); put("bot_id", b.id) })
    }
    val target = options.getOrNull(picked)
    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).imePadding().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("Ask", fontSize = Type.title, fontWeight = FontWeight.SemiBold, color = c.ink)
        Muted("About $title${quote?.let { " · “${it.take(120)}”" } ?: ""}. The agent gets the folio as a reference and reads what it needs.")
        OutlinedTextField(text, { text = it }, Modifier.fillMaxWidth().heightIn(min = 90.dp), placeholder = { Text("Your question") })
        error?.let { Text(it, fontSize = Type.small, color = c.danger) }
        if (targets == null && error == null) Muted("Loading…")
        else if (options.isEmpty()) Muted("No agent to ask: this workspace has no bot and no session wrote this folio. Launch an agent instead.")
        else Choice("Send to", target?.label ?: "", options.mapIndexed { i, o -> i to o.label }) { picked = it }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            SmallButton(null, "Launch instead") {
                onDone()
                Graph.nav.open(Route.Composer(text = listOfNotNull(text.trim().ifEmpty { null }, "Folio: /folios/$slug" + (page?.let { "?page=$it" } ?: "")).joinToString("\n\n")))
            }
            SmallButton("send", "Ask", filled = true, enabled = !busy && text.isNotBlank() && target != null) {
                val t = target ?: return@SmallButton
                busy = true
                Graph.scope.launch {
                    try {
                        val body = buildJsonObject {
                            put("text", text.trim()); put("rev", rev)
                            page?.let { put("page", it) }; section?.takeIf { it.isNotEmpty() }?.let { put("section", it) }; quote?.let { put("quote", it) }
                            t.body.forEach { (k, v) -> put(k, v) }
                        }
                        val answer = Graph.home.runAction("folio.ask", mapOf("workspace" to ws, "slug" to slug), body)
                        Graph.toast("Asked ${t.label.substringBefore(" · ")}")
                        onDone()
                        openAnswer(answer)
                    } catch (e: HomeException) {
                        Graph.toast(if (e.uncertain) "No answer from Home: check the chat before asking again" else e.message ?: "Not sent")
                    } finally { busy = false }
                }
            }
        }
    }
}

/** Problems (the web's Problems panel): what the check found in this rev, and Ask the author to fix. */
@Composable
fun ProblemsPanel(d: FolioDetail, ws: String, slug: String, onDone: () -> Unit) {
    val c = LocalLp.current
    var targets by remember { mutableStateOf<List<FolioTarget>?>(null) }
    var busy by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { targets = runCatching { Graph.home.get("/api/folios/${enc(ws)}/${enc(slug)}/targets", ListSerializer(FolioTarget.serializer())) }.getOrDefault(emptyList()) }
    val first = targets?.firstOrNull()
    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        val errors = d.problems.count { it.severity == "error" }
        Text("Problems", fontSize = Type.title, fontWeight = FontWeight.SemiBold, color = c.ink)
        Muted("$errors error${if (errors == 1) "" else "s"}, ${d.problems.size - errors} warning${if (d.problems.size - errors == 1) "" else "s"} in rev ${d.rev.toInt()}")
        for (p in d.problems) Column(Modifier.fillMaxWidth().border(1.dp, if (p.severity == "error") c.danger else c.line2, RoundedCornerShape(8.dp)).padding(10.dp)) {
            Text("${p.code} · ${p.file}${p.line?.let { ":${it.toInt()}" } ?: ""}", fontSize = Type.tiny, color = if (p.severity == "error") c.danger else c.ink3)
            Text(p.message, fontSize = Type.small, color = c.ink)
            p.hint?.let { Text(it, fontSize = Type.small, color = c.ink3) }
        }
        if (targets != null && first == null) Muted("No agent wrote it yet")
        SmallButton("send", "Ask the author to fix", filled = true, enabled = first != null && !busy) {
            val t = first ?: return@SmallButton
            busy = true
            Graph.scope.launch {
                try {
                    val answer = Graph.home.runAction("folio.ask-fix", mapOf("workspace" to ws, "slug" to slug), buildJsonObject {
                        put("kind", t.kind); t.bot_id?.let { put("bot_id", it) }; t.thread_id?.let { put("thread_id", it) }; t.session_id?.let { put("session_id", it) }
                    })
                    Graph.toast("Asked ${t.label} to fix the problems")
                    onDone()
                    openAnswer(answer)
                } catch (e: HomeException) {
                    Graph.toast(if (e.uncertain) "No answer from Home: check the chat before asking again" else e.message ?: "Not sent")
                } finally { busy = false }
            }
        }
        first?.let { Muted("Goes to ${it.label}${if (it.detail.isNotEmpty()) " · ${it.detail}" else ""}") }
    }
}

// ------------------------------------------------------------------------------------------------ Mermaid

/** The fixed origin of the app's own web bundles in a WebView: requests to it are answered from the APK's assets. */
const val ASSETS_ORIGIN = "https://appassets.androidplatform.net"

/** A WebView client that answers [ASSETS_ORIGIN]/web/<file> from the assets and refuses every other request. */
class AssetsOnlyClient(private val context: android.content.Context) : WebViewClient() {
    override fun shouldInterceptRequest(view: WebView?, request: WebResourceRequest?): WebResourceResponse? {
        val url = request?.url ?: return refused()
        val scheme = url.scheme?.lowercase()
        if (scheme == "data" || scheme == "blob" || scheme == "about") return null
        if ("${url.scheme}://${url.host}" == ASSETS_ORIGIN && url.path?.startsWith("/web/") == true) {
            val name = url.path!!.removePrefix("/web/")
            if (name.matches(Regex("[A-Za-z0-9_.-]+"))) return runCatching {
                WebResourceResponse(if (name.endsWith(".css")) "text/css" else "text/javascript", "utf-8", context.assets.open("web/$name"))
            }.getOrElse { refused() }
        }
        return refused()
    }
    override fun shouldOverrideUrlLoading(view: WebView?, request: WebResourceRequest?) = true
    private fun refused() = WebResourceResponse("text/plain", "utf-8", 403, "Refused", emptyMap(), ByteArrayInputStream(ByteArray(0)))
}

private const val MERMAID_CSP = "default-src 'none'; script-src $ASSETS_ORIGIN 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; font-src data:"

/** The page that draws one diagram with the website's Mermaid and settings (strict, no HTML labels), then reports its height or its error. */
private fun mermaidDoc(source: String, dark: Boolean, paper: String, ink: String): String {
    val src = LpJson.encodeToString(JsonElement.serializer(), JsonPrimitive(source)).replace("</", "<\\/")
    return """<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="$MERMAID_CSP"><meta name="viewport" content="width=device-width,initial-scale=1">
<style>html,body{margin:0;background:$paper;color:$ink;font:13px system-ui,sans-serif}#d{padding:8px;overflow-x:auto}#d svg{max-width:none;height:auto}</style>
<script src="$ASSETS_ORIGIN/web/mermaid.min.js"></script></head><body><div id="d"></div><script>
(async()=>{try{mermaid.initialize({startOnLoad:false,securityLevel:"strict",theme:${if (dark) "\"dark\"" else "\"neutral\""},htmlLabels:false,flowchart:{htmlLabels:false},fontFamily:"inherit"});
const r=await mermaid.render("m1",$src);const d=document.getElementById("d");d.innerHTML=r.svg;
for(const el of d.querySelectorAll("image,feImage,foreignObject"))el.remove();
for(const el of d.querySelectorAll("*"))for(const n of ["href","xlink:href"])if(el.hasAttribute(n)&&!el.getAttribute(n).trim().startsWith("#"))el.removeAttribute(n);
LpMermaid.size(Math.ceil(document.documentElement.scrollHeight));}catch(e){LpMermaid.error(String((e&&e.message)||e).split("\n").slice(0,3).join(" ").slice(0,300));}})();
</script></body></html>"""
}

/** What the diagram page may tell the app: its height, or why it cannot draw. Nothing else crosses. */
private class MermaidBridge(val onSize: (Int) -> Unit, val onError: (String) -> Unit) {
    @JavascriptInterface fun size(px: Int) = onSize(px)
    @JavascriptInterface fun error(message: String) = onError(message)
}

/**
 * A ```mermaid block, drawn like the website (its Mermaid build from the APK's assets, strict mode, the theme's
 * dark or neutral look) in a WebView that loads nothing else: no network, no files, one bridge for the height and
 * the error. A diagram that does not parse shows "This diagram cannot draw" with its source.
 */
@SuppressLint("SetJavaScriptEnabled", "JavascriptInterface")
@Composable
fun MermaidDiagram(body: String) {
    val c = LocalLp.current
    var height by remember(body, c.dark) { mutableIntStateOf(0) }
    var error by remember(body, c.dark) { mutableStateOf<String?>(null) }
    val doc = remember(body, c.dark) { mermaidDoc(body, c.dark, hexOf(c.paper), hexOf(c.ink)) }
    if (error != null) {
        Column(Modifier.fillMaxWidth().border(1.dp, c.attnLine, RoundedCornerShape(8.dp)).padding(10.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text("This diagram cannot draw", fontSize = Type.small, fontWeight = FontWeight.SemiBold, color = c.attn)
            Text("F702 · $error", fontSize = Type.tiny, color = c.ink3)
            CodeBlock(body.trimEnd())
        }
        return
    }
    Box(Modifier.fillMaxWidth().height(if (height > 0) height.dp else 120.dp).border(1.dp, c.line2, RoundedCornerShape(8.dp))) {
        if (height == 0) Muted("Drawing the diagram…", Modifier.padding(8.dp))
        AndroidView(factory = { context ->
            WebView(context).apply {
                settings.javaScriptEnabled = true
                settings.allowFileAccess = false
                settings.allowContentAccess = false
                settings.domStorageEnabled = false
                setBackgroundColor(android.graphics.Color.TRANSPARENT)
                webViewClient = AssetsOnlyClient(context)
                val main = android.os.Handler(android.os.Looper.getMainLooper())
                addJavascriptInterface(MermaidBridge({ px -> main.post { height = px.coerceIn(40, 4000) } }, { m -> main.post { error = m } }), "LpMermaid")
            }
        }, update = { view ->
            if (view.tag != doc) { view.tag = doc; view.loadDataWithBaseURL("$ASSETS_ORIGIN/", doc, "text/html", "utf-8", null) }
        }, modifier = Modifier.fillMaxWidth().height(if (height > 0) height.dp else 120.dp))
    }
}

fun hexOf(color: androidx.compose.ui.graphics.Color) = "#%06x".format(color.value.toLong().shr(32).toInt() and 0xFFFFFF)

// ------------------------------------------------------------------------------------------------ sketch data bridge

/** The script that runs first in a sketch: `folio.data` over the app's bridge, limited to the sketch's prefix. */
fun sketchBridgeScript(prefix: String): String {
    val p = LpJson.encodeToString(JsonElement.serializer(), JsonPrimitive(prefix))
    return """<script>(()=>{let n=0;const waiting=new Map();
window.__lpAnswer=(id,ok,value)=>{const w=waiting.get(id);if(!w)return;waiting.delete(id);ok?w[0](value):w[1](new Error(value));};
const call=(op,key,value)=>new Promise((ok,ko)=>{const id=++n;waiting.set(id,[ok,ko]);let v=null;if(op==="set"){try{v=JSON.stringify(value);}catch(e){v=null;}if(v===undefined)v=null;}LpSketch.call(id,op,String(key??""),v);});
window.folio=Object.freeze({prefix:$p,data:Object.freeze({get:(k)=>call("get",k),set:(k,v)=>call("set",k,v),delete:(k)=>call("delete",k),list:(p)=>call("list",p??$p)})});})();</script>"""
}

/**
 * The sketch's only way out (the web's postMessage bridge): `folio.data` calls, each checked here (the sketch's key
 * prefix, the key format, 64 KB values, 60 calls every 10 seconds) before it calls Home's data API of this folio.
 */
class SketchBridge(private val view: () -> WebView?, private val ws: String, private val slug: String, private val prefix: String, private val readOnly: Boolean) {
    private val budget = CallBudget()
    private val main = android.os.Handler(android.os.Looper.getMainLooper())
    private val base = "/api/folios/${enc(ws)}/${enc(slug)}/data"
    private fun keyPath(key: String) = key.split('/').joinToString("/") { enc(it) }

    private fun answer(id: Int, ok: Boolean, value: JsonElement) {
        val v = LpJson.encodeToString(JsonElement.serializer(), value).replace("\u2028", "\\u2028").replace("\u2029", "\\u2029")
        main.post { view()?.evaluateJavascript("window.__lpAnswer($id,$ok,$v)", null) }
    }

    @JavascriptInterface
    fun call(id: Int, op: String, key: String, valueJson: String?) {
        val why = if (!budget.take(System.currentTimeMillis())) "too many data calls: at most 60 every 10 seconds" else refuseSketchCall(op, key, valueJson, prefix, readOnly)
        if (why != null) { answer(id, false, JsonPrimitive(why)); return }
        Graph.scope.launch {
            try {
                val value: JsonElement = when (op) {
                    "get" -> {
                        val r = Graph.home.raw("GET", "$base/${keyPath(key)}")
                        if (r.status == 404) JsonNull
                        else if (r.status >= 400) throw HomeException(dev.launchpad.android.net.Failure.Other, LpJson.parseToJsonElement(String(r.bytes)).str("error") ?: "Home answered ${r.status}")
                        else LpJson.parseToJsonElement(String(r.bytes)).jsonObject["value"] ?: JsonNull
                    }
                    "list" -> {
                        val entries = Graph.home.getJson("$base?prefix=${enc(key.ifEmpty { prefix })}")
                        JsonArray((entries as? JsonArray).orEmpty().mapNotNull { e -> e.str("key")?.let { JsonPrimitive(it) } })
                    }
                    "set" -> {
                        Graph.home.write("PUT", "$base/${keyPath(key)}", buildJsonObject { put("value", LpJson.parseToJsonElement(valueJson!!)) })
                        JsonPrimitive(true)
                    }
                    else -> { Graph.home.write("DELETE", "$base/${keyPath(key)}"); JsonPrimitive(true) }
                }
                answer(id, true, value)
            } catch (e: HomeException) {
                answer(id, false, JsonPrimitive(e.message ?: "Home refused"))
            } catch (e: kotlinx.serialization.SerializationException) {
                answer(id, false, JsonPrimitive("the value is not JSON"))
            }
        }
    }
}

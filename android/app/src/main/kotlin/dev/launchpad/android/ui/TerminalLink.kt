package dev.launchpad.android.ui

import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.launchpad.android.Graph
import dev.launchpad.android.data.LpJson
import dev.launchpad.android.data.TerminalOffset
import dev.launchpad.android.data.binaryFrame
import dev.launchpad.android.data.inputFrames
import dev.launchpad.android.data.reconnectDelay
import dev.launchpad.android.net.HomeException
import kotlinx.coroutines.launch
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.longOrNull
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import okio.ByteString.Companion.toByteString
import java.net.URLEncoder
import java.util.Base64

/** The state of a terminal's own connection, shown in its bar. */
enum class TermConn(val label: String) { Connecting("connecting"), Reconnecting("reconnecting"), Live("live"), Exited("exited") }

/**
 * One terminal's WebSocket (web/src/features/terminals/TerminalView.tsx), opened natively; the emulator is xterm.js in
 * a WebView that `js` runs scripts in. Output goes to the emulator in order and is acknowledged once rendered (the
 * daemon stops sending past its window); keystrokes come back from the emulator. After a drop it reconnects with
 * `?offset=` (500 ms · 2^n, at most 10 s) until the screen leaves or the terminal exited; 60 s without a message (Home
 * pings every 25 s) means the socket is dead. Everything runs on the main thread.
 */
class TerminalLink(private val id: String, private val js: (String) -> Unit) {
    private val main = Handler(Looper.getMainLooper())

    var conn by mutableStateOf(TermConn.Connecting)
        private set
    /** The exit code once the process ended (null code: killed by a signal). */
    var exit by mutableStateOf<Pair<Boolean, Long?>>(false to null)
        private set
    /** The PTY size (rows to cols) while another viewer decides it, else null. */
    var shared by mutableStateOf<Pair<Int, Int>?>(null)
        private set
    /** The key bar's sticky Ctrl: applied to the next letter typed. */
    var ctrl by mutableStateOf(false)
    /** The emulator's cursor-key mode (full-screen programs ask for `ESC O x` arrows). */
    var applicationCursor = false
        private set
    /** Called when the process exits (the list refreshes). */
    var onExit: () -> Unit = {}

    private var socket: WebSocket? = null
    private var opened = false
    private var gen = 0
    private var retry = 0
    private var retrying: Runnable? = null
    private var heardAt = 0L
    private var wanted = false
    private var pageLoaded = false
    private var gone = false
    private var everLive = false
    private val offset = TerminalOffset()
    private var owner = "self"
    private var claiming = false
    private var sent = ""
    private var proposed: Pair<Int, Int>? = null
    private val pending = StringBuilder()
    private var flushing = false
    private val watchdog = object : Runnable {
        override fun run() {
            check()
            if (wanted) main.postDelayed(this, 5_000)
        }
    }

    /** The emulator page is ready: connect if the screen is shown. */
    fun loaded() {
        pageLoaded = true
        if (wanted && socket == null) connect()
    }

    /** The screen is shown (again): connect now. */
    fun start() {
        if (wanted) return
        wanted = true
        retry = 0
        if (pageLoaded && socket == null) connect()
        main.removeCallbacks(watchdog)
        main.postDelayed(watchdog, 5_000)
    }

    /** The screen left or went to the background: close, and stop reconnecting. */
    fun stop() {
        wanted = false
        main.removeCallbacks(watchdog)
        cancelRetry()
        drop()
    }

    /** The terminal no longer exists (the list says so): stop for good. */
    fun forget() {
        gone = true
        stop()
    }

    private fun drop() {
        val old = socket
        socket = null
        opened = false
        gen++
        old?.close(1000, null)
    }

    private fun cancelRetry() {
        retrying?.let { main.removeCallbacks(it) }
        retrying = null
    }

    private fun connect() {
        if (!wanted || !pageLoaded || gone || exit.first) return
        cancelRetry()
        val mine = ++gen
        conn = if (everLive) TermConn.Reconnecting else TermConn.Connecting
        heardAt = System.currentTimeMillis()
        opened = false
        sent = ""
        claiming = false
        val path = "/api/terminals/${URLEncoder.encode(id, "UTF-8").replace("+", "%20")}/ws${offset.query()}"
        Graph.scope.launch {
            try {
                val ws = Graph.home.terminalSocket(path, Listener(mine))
                if (mine != gen || !wanted) ws.cancel() else socket = ws
            } catch (e: HomeException) {
                if (mine == gen) later()
            }
        }
    }

    /** Retries after the backoff while the screen is shown. */
    private fun later() {
        socket = null
        opened = false
        if (!wanted || gone || exit.first) return
        conn = TermConn.Reconnecting
        cancelRetry()
        val r = Runnable { retrying = null; connect() }
        retrying = r
        main.postDelayed(r, reconnectDelay(retry))
        retry = minOf(retry + 1, 10)
    }

    /** Replaces a socket that hangs while connecting or went silent; connects when nothing is pending. */
    private fun check() {
        if (!wanted || gone || exit.first) return
        val quiet = System.currentTimeMillis() - heardAt
        when {
            // Nothing open, nothing planned, and no connection under way for 10 s.
            socket == null && retrying == null && quiet > 10_000 -> { retry = 0; connect() }
            socket != null && !opened && quiet > 10_000 -> restart()
            socket != null && opened && quiet > 60_000 -> restart()
        }
    }

    /** Drops the current socket without waiting for its close handshake, then connects again. */
    fun restart() {
        val old = socket
        socket = null
        gen++
        old?.cancel()
        retry = 0
        connect()
    }

    // ---------------------------------------------------------------- from the emulator (bridge threads → main)

    /** Typed data (xterm's `onData`): a sticky Ctrl turns the next letter into its control character. */
    fun input(data: String) {
        var d = data
        if (ctrl) dev.launchpad.android.data.TerminalKeys.ctrl(d)?.let { d = it; ctrl = false }
        send(d.toByteArray(Charsets.UTF_8))
    }

    fun binary(data: String) = send(binaryFrame(data))

    private fun send(bytes: ByteArray) {
        val ws = socket ?: return
        if (!opened) return
        claim()
        for (frame in inputFrames(bytes)) ws.send(frame.toByteString())
    }

    /** The emulator rendered `bytes` of connection `c`'s window `epoch`: credit the daemon. */
    fun rendered(c: Int, epoch: Long, bytes: Int) {
        if (c != gen || !opened) return
        socket?.send("""{"type":"ack","epoch":$epoch,"bytes":$bytes}""")
    }

    /** The size the emulator would fit; the daemon applies it only while this viewer owns the size. */
    fun fitted(rows: Int, cols: Int) {
        proposed = rows to cols
        sendSize()
    }

    fun mode(applicationCursor: Boolean) { this.applicationCursor = applicationCursor }

    private fun sendSize() {
        val (rows, cols) = proposed ?: return
        if (!opened) return
        val message = """{"type":"resize","rows":$rows,"cols":$cols}"""
        if (message != sent) { sent = message; socket?.send(message) }
    }

    /** Typing, pasting or Use this size takes the PTY size from another viewer. */
    fun claim() {
        if (owner == "self" || claiming || !opened) return
        claiming = true
        sendSize()
        socket?.send("""{"type":"claim"}""")
    }

    // ---------------------------------------------------------------- to the emulator

    private fun queue(script: String) {
        pending.append(script).append(';')
        if (flushing) return
        flushing = true
        main.post {
            flushing = false
            val all = pending.toString()
            pending.setLength(0)
            if (all.isNotEmpty()) js(all)
        }
    }

    private fun takeSize(o: String, rows: Int, cols: Int) {
        owner = o
        claiming = false
        shared = if (o == "self") null else rows to cols
    }

    private inner class Listener(private val mine: Int) : WebSocketListener() {
        private fun on(block: () -> Unit) { main.post { if (mine == gen) block() } }

        override fun onOpen(webSocket: WebSocket, response: Response) = on {
            opened = true
            everLive = true
            retry = 0
            heardAt = System.currentTimeMillis()
            conn = TermConn.Live
        }

        override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
            val b64 = Base64.getEncoder().encodeToString(bytes.toByteArray())
            val n = bytes.size
            on {
                heardAt = System.currentTimeMillis()
                // Counted when handed to the emulator: queued writes are parsed even if the socket drops.
                offset.data(n)
                queue("lp.data('$b64')")
            }
        }

        override fun onMessage(webSocket: WebSocket, text: String) {
            val m = runCatching { LpJson.parseToJsonElement(text) as? JsonObject }.getOrNull() ?: return
            fun s(k: String) = (m[k] as? JsonPrimitive)?.contentOrNull
            fun n(k: String) = (m[k] as? JsonPrimitive)?.longOrNull
            fun i(k: String) = (m[k] as? JsonPrimitive)?.intOrNull ?: 0
            on {
                heardAt = System.currentTimeMillis()
                when (val type = s("type")) {
                    "reset", "resume" -> {
                        val o = s("owner") ?: "self"
                        takeSize(o, i("rows"), i("cols"))
                        sent = ""
                        offset.control(n("offset") ?: 0)
                        queue("lp.$type($mine,${n("epoch") ?: 0},${i("rows")},${i("cols")},${quote(o)})")
                    }
                    "ready" -> queue("lp.ready()")
                    "size" -> {
                        val o = s("owner") ?: "self"
                        takeSize(o, i("rows"), i("cols"))
                        queue("lp.size(${i("rows")},${i("cols")},${quote(o)})")
                    }
                    "exit" -> {
                        exit = true to n("code")
                        conn = TermConn.Exited
                        onExit()
                    }
                    "error" -> Graph.toast(s("message") ?: "Terminal error")
                    else -> {}
                }
            }
        }

        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
            webSocket.close(1000, null)
        }

        override fun onClosed(webSocket: WebSocket, code: Int, reason: String) = on { later() }

        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) = on { later() }
    }

    companion object {
        /** A JavaScript string literal. */
        fun quote(s: String): String = LpJson.encodeToString(String.serializer(), s).replace("\u2028", "\\u2028").replace("\u2029", "\\u2029")
    }
}

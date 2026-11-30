package dev.launchpad.android.data

import dev.launchpad.android.gen.Project
import dev.launchpad.android.gen.TerminalInfo

// The pure parts of the integrated terminals (web/src/features/terminals/lib.ts, keybar.ts, TerminalView.tsx):
// labels and states, the phone key bar's bytes, input frames and the output offset kept across reconnects.

/** The web's `terminalStatus`: running a command, idle, running, or exited with its code. */
fun terminalStatus(t: TerminalInfo): String = when {
    t.alive && t.busy == true -> "running a command"
    t.alive && t.kind == "shell" && t.busy == false -> "idle"
    t.alive -> "running"
    else -> "exited" + (t.exit_code?.let { " ${it.toLong()}" } ?: "")
}

/** Closing stops the process: ask first for agent TUIs and running commands. Idle shells close at once (`closeNeedsConfirm`). */
fun closeNeedsConfirm(t: TerminalInfo): Boolean = t.alive && (t.kind != "shell" || t.busy != false)

/** The question of the web's stop bar. */
fun closeQuestion(t: TerminalInfo): String =
    if (t.kind == "tui") "Stop the agent TUI “${t.title}”? The TUI process ends; Re-attach the agent from its page to continue."
    else "Stop the command running in ${terminalName(t)}?"

/** The last part of a folder path (`/a/b` → `b`). */
fun folderName(path: String): String = path.trimEnd('/', '\\').split('/', '\\', ':').lastOrNull()?.ifEmpty { null } ?: path

/** The tab label: the folder, or the agent's title for a TUI. */
fun terminalName(t: TerminalInfo): String = if (t.kind == "tui") t.title else t.folder.ifEmpty { folderName(t.cwd) }

fun terminalKind(t: TerminalInfo): String = when (t.kind) { "tui" -> "TUI"; "command" -> "Command"; else -> "Shell" }

/** The terminals of a workspace, through their folder (`useScopedTerminals`). */
fun scopedTerminals(all: List<TerminalInfo>, workspace: String, projects: List<Project>): List<TerminalInfo> {
    val mine = projects.filter { it.workspace_id == workspace }
    return all.filter { t -> (t.project_id != null && mine.any { it.id == t.project_id }) || (t.cwd.isNotEmpty() && mine.any { t.cwd == it.path || t.cwd.startsWith(it.path + "/") }) }
}

/** The phone key bar (web/src/mobile/TerminalsView.tsx, keybar.ts). */
object TerminalKeys {
    const val TAB = "\t"
    const val ESC = "\u001b"
    const val CLEAR = "\u000c"
    const val CTRL_C = "\u0003"
    const val CTRL_R = "\u0012"
    const val CTRL_A = "\u0001"
    const val CTRL_E = "\u0005"
    const val CTRL_U = "\u0015"
    const val CTRL_W = "\u0017"
    const val CTRL_D = "\u0004"

    /** Sticky Ctrl: a single letter or `@[\]^_` becomes its control character; anything else is not changed (null). */
    fun ctrl(typed: String): String? {
        if (typed.length != 1) return null
        val ch = typed[0]
        if (!(ch in 'a'..'z' || ch in 'A'..'Z' || ch in "@[\\]^_")) return null
        return (ch.uppercaseChar().code and 0x1f).toChar().toString()
    }

    /** An arrow (`A` up, `B` down, `C` right, `D` left): `ESC [ x`, or `ESC O x` in application cursor mode. */
    fun arrow(direction: Char, applicationCursor: Boolean): String {
        require(direction in "ABCD") { "not an arrow: $direction" }
        return "\u001b${if (applicationCursor) 'O' else '['}$direction"
    }
}

/** Keystrokes as binary frames of at most 64 KiB (the daemon's `INPUT_CHUNK`). */
fun inputFrames(bytes: ByteArray, max: Int = 64 * 1024): List<ByteArray> =
    if (bytes.isEmpty()) emptyList() else (bytes.indices step max).map { bytes.copyOfRange(it, minOf(it + max, bytes.size)) }

/** xterm's `onBinary`: one byte per character. */
fun binaryFrame(data: String): ByteArray = ByteArray(data.length) { (data[it].code and 0xff).toByte() }

/** The wait before reconnect number `retry` (0, 1, …): 500 ms · 2^n, at most 10 s. */
fun reconnectDelay(retry: Int): Long = minOf(500L shl retry.coerceIn(0, 20), 10_000L)

/**
 * The absolute output offset after the last byte handed to the emulator: unknown (null) before the first `reset` or
 * `resume`, which set it; each output frame adds its length. A reconnect asks for `?offset=` so only what was missed
 * comes again.
 */
class TerminalOffset {
    var value: Long? = null
        private set

    fun control(offset: Long) { value = offset }

    fun data(bytes: Int) { value = value?.plus(bytes) }

    /** The query of the next connection. */
    fun query(): String = value?.let { "?offset=$it" } ?: ""
}

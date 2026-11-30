package dev.launchpad.android.data

// The checks of a sketch's data bridge (web/src/lib/folioSketch.ts, the same rules as Home's
// `folio_check::sketch_prefix`): a sketch reads and writes only the keys of its own prefix, within the data API's
// limits. Pure, tested by FolioSketchTest.

const val DATA_VALUE_MAX = 64 * 1024
const val BRIDGE_CALLS = 60
const val BRIDGE_WINDOW_MS = 10_000L

private val KEY = Regex("^[A-Za-z0-9_.:/-]{1,200}$")

/** The data key prefix of a sketch: its `data:` field verbatim, else its file name (without `.html`), else its id, then `:`. */
fun sketchPrefix(data: String?, src: String?, id: String?): String {
    if (!data.isNullOrEmpty()) return data
    val base = if (!src.isNullOrEmpty()) src.substringAfterLast('/').removeSuffix(".html") else id?.takeIf { it.isNotEmpty() } ?: "sketch"
    return "$base:"
}

/** Why the reader refuses a bridge call, or null. `valueJson`: a set's value as JSON text. */
fun refuseSketchCall(op: String, key: String, valueJson: String?, prefix: String, readOnly: Boolean): String? {
    if (op !in setOf("get", "set", "delete", "list")) return "unknown call $op"
    if (if (op == "list") !key.startsWith(prefix) && key != "" else !key.startsWith(prefix)) return "the key $key is outside this sketch's prefix $prefix"
    if (op != "list" && !KEY.matches(key)) return "a key is 1 to 200 letters, digits and _ . : / -"
    if ((op == "set" || op == "delete") && readOnly) return "this view is read-only: data changes only on the latest rev"
    if (op == "set") {
        if (valueJson == null || valueJson == "undefined") return "the value is not JSON"
        if (valueJson.length > DATA_VALUE_MAX) return "the value is over 64 KB"
    }
    return null
}

/** At most [BRIDGE_CALLS] calls every [BRIDGE_WINDOW_MS]: `take(now)` answers whether one more call fits. */
class CallBudget(private val calls: Int = BRIDGE_CALLS, private val window: Long = BRIDGE_WINDOW_MS) {
    private val times = ArrayDeque<Long>()

    @Synchronized
    fun take(now: Long): Boolean {
        while (times.isNotEmpty() && now - times.first() >= window) times.removeFirst()
        if (times.size >= calls) return false
        times.addLast(now)
        return true
    }
}

/** A quote of selected text and its context, as a comment mark stores it (`prefix` and `suffix`: up to 30 characters around it). */
data class Quote(val quote: String, val prefix: String, val suffix: String)

/** The quote of `text[start, end)`: trimmed, at most 400 characters, at least 3, with 30 characters of context on each side. */
fun quoteOf(text: String, start: Int, end: Int): Quote? {
    val a = minOf(start, end).coerceIn(0, text.length)
    val b = maxOf(start, end).coerceIn(0, text.length)
    val raw = text.substring(a, b)
    val q = raw.trim()
    if (q.length < 3) return null
    val lead = raw.length - raw.trimStart().length
    val from = a + lead
    val to = from + q.length
    return Quote(q.take(400), text.substring(maxOf(0, from - 30), from), text.substring(to, minOf(text.length, to + 30)))
}

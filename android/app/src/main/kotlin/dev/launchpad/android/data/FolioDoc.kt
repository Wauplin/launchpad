package dev.launchpad.android.data

/**
 * A folio page cut into what the native reader draws, following the outline Home computed for it
 * (crates/automation/src/folio_split.rs, the same cuts as web/src/lib/folioSplit.ts): Markdown runs, headings with
 * their ids, containers (`:::name{attrs} title`) with their own parts, and fences (typed blocks and code). Pure, so
 * it is unit tested (FolioDocTest).
 */
object FolioDoc {
    /** One item of Home's outline (`FolioOutlineItem`, tag `t`). Lines are 1-based; `end` is the closing line. */
    data class Item(val t: String, val line: Int, val end: Int = line, val level: Int = 0, val id: String = "", val text: String = "", val name: String = "", val attrs: String = "", val title: String = "", val lang: String = "", val info: String = "", val depth: Int = 0, val closed: Boolean = true)

    sealed interface Part {
        data class Markdown(val text: String) : Part
        data class Heading(val level: Int, val id: String, val text: String) : Part
        data class Container(val name: String, val attrs: Map<String, String>, val title: String, val parts: List<Part>, val line: Int) : Part
        data class Fence(val lang: String, val info: String, val body: String, val line: Int) : Part
    }

    /** `{tone=verdict open #id .class}` or `tone=verdict open` → key to value (a bare word maps to ""). */
    fun attrs(raw: String): Map<String, String> {
        val out = LinkedHashMap<String, String>()
        for (word in Regex("""[^\s{}]+(?:="[^"]*")?""").findAll(raw.trim().removePrefix("{").removeSuffix("}"))) {
            val w = word.value
            when {
                w.startsWith("#") -> out["id"] = w.removePrefix("#")
                '=' in w -> out[w.substringBefore('=')] = w.substringAfter('=').trim('"')
                else -> out[w] = ""
            }
        }
        return out
    }

    /** A heading's text without its `{#id}`. */
    fun headingText(text: String): String = text.replace(Regex("""\s*\{#[^}]*}\s*$"""), "").trim()

    /** The parts of a whole page: front matter left out. */
    fun parse(text: String, items: List<Item>, frontEnd: Int? = null): List<Part> {
        val lines = lines(text)
        return parts(lines, items, (frontEnd ?: 0) + 1, lines.size, 0)
    }

    /** The lines of a text without their endings (a final newline adds no line), like the splitter. */
    fun lines(text: String): List<String> {
        val v = text.split('\n').map { it.removeSuffix("\r") }
        return if (text.endsWith('\n')) v.dropLast(1) else v
    }

    private fun parts(lines: List<String>, items: List<Item>, from: Int, to: Int, depth: Int): List<Part> {
        val out = ArrayList<Part>()
        val md = StringBuilder()
        fun flush() {
            if (md.isNotBlank()) out += Part.Markdown(md.toString().trimEnd())
            md.setLength(0)
        }
        val blocks = items.filter { (it.t == "container" || it.t == "fence") && it.depth == depth && it.line in from..to }.associateBy { it.line }
        val headings = items.filter { it.t == "heading" && it.line in from..to }.associateBy { it.line }
        var n = from
        while (n <= to) {
            val block = blocks[n]
            val heading = headings[n]
            when {
                block != null -> {
                    flush()
                    // An unclosed block runs to the end of its range.
                    val end = if (block.closed) block.end.coerceAtMost(to + 1) else to + 1
                    if (block.t == "container") {
                        out += Part.Container(block.name, attrs(block.attrs), block.title, parts(lines, items, n + 1, end - 1, depth + 1), block.line)
                    } else {
                        val body = (n + 1..end - 1).filter { it in 1..lines.size }.joinToString("\n") { lines[it - 1] }
                        out += Part.Fence(block.lang, block.info, body, block.line)
                    }
                    n = end + 1
                    continue
                }
                heading != null -> {
                    flush()
                    out += Part.Heading(heading.level, heading.id, headingText(heading.text))
                }
                else -> md.append(lines.getOrElse(n - 1) { "" }).append('\n')
            }
            n++
        }
        flush()
        return out
    }

    /** Cards, columns, tabs and scope: each `###` heading inside starts a section, with the parts under it. */
    fun sections(parts: List<Part>): List<Pair<Part.Heading?, List<Part>>> {
        val out = ArrayList<Pair<Part.Heading?, MutableList<Part>>>()
        for (p in parts) {
            if (p is Part.Heading && p.level == 3) out += p to ArrayList()
            else {
                if (out.isEmpty()) out += null to ArrayList()
                out.last().second += p
            }
        }
        return out
    }
}

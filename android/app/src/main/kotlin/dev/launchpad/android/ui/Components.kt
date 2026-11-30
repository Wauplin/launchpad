package dev.launchpad.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.launchpad.android.data.Tone

/** Sizes of the web app (11/12/13/15/18), in sp so the system font scale applies. */
object Type {
    val tiny = 11.sp
    val small = 12.sp
    val body = 14.sp
    val title = 16.sp
    val big = 20.sp
}

@Composable
fun toneColor(tone: Tone): Color = LocalLp.current.let { c ->
    when (tone) {
        Tone.Running -> c.work
        Tone.Needs -> c.attn
        Tone.Done -> c.ok
        Tone.Failed -> c.danger
        Tone.Idle -> c.line
    }
}

/** A status dot; the row's text says the state too, so it is hidden from TalkBack. */
@Composable
fun Dot(color: Color, modifier: Modifier = Modifier) {
    Box(modifier.size(10.dp).clip(CircleShape).background(color).clearAndSetSemantics {})
}

/** A text-glyph button (‹ ⌕ ⋯ ↗) with a 48 dp target and a spoken name. */
@Composable
fun GlyphButton(glyph: String, description: String, onClick: () -> Unit, modifier: Modifier = Modifier, color: Color = LocalLp.current.ink2) {
    Box(
        modifier.defaultMinSize(48.dp, 48.dp).clip(CircleShape).clickable(role = Role.Button, onClick = onClick).semantics { contentDescription = description },
        contentAlignment = Alignment.Center,
    ) {
        Text(glyph, fontSize = 20.sp, color = color, modifier = Modifier.clearAndSetSemantics {})
    }
}

/** A web icon as a button, with a 48 dp target and a spoken name. */
@Composable
fun IconAction(icon: String, description: String, onClick: () -> Unit, modifier: Modifier = Modifier, rotate: Float = 0f, color: Color = LocalLp.current.ink2) {
    Box(
        modifier.defaultMinSize(48.dp, 48.dp).clip(CircleShape).clickable(role = Role.Button, onClick = onClick).semantics { contentDescription = description },
        contentAlignment = Alignment.Center,
    ) { LpIcon(icon, Modifier.rotate(rotate), size = 20.dp, color = color) }
}

/**
 * A detail page's bar (the web's `PhoneBar`): ‹, the title on up to two lines, the page's own buttons, then the
 * connection status only while it warns. It replaces the shell's section bar.
 */
@Composable
fun ScreenBar(title: String, onBack: () -> Unit, actions: @Composable RowScope.() -> Unit = {}) {
    val c = LocalLp.current
    Column(Modifier.background(c.chrome).statusBarsPadding()) {
        Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconAction("chev", "Back", onBack, rotate = 90f)
            Text(title, Modifier.weight(1f).semantics { heading() }, fontSize = Type.title, fontWeight = FontWeight.SemiBold, color = c.ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
            actions()
            StatusButton(warningsOnly = true)
        }
        HorizontalDivider(color = c.line)
    }
}

@Composable
fun SectionTitle(text: String, action: String? = null, onAction: () -> Unit = {}) {
    val c = LocalLp.current
    Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp, top = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(text.uppercase(), Modifier.weight(1f).padding(vertical = 8.dp).semantics { heading() }, fontSize = Type.tiny, fontWeight = FontWeight.SemiBold, color = c.ink3, letterSpacing = 0.6.sp)
        if (action != null) TextButton(onClick = onAction) { Text(action, fontSize = Type.small) }
    }
}

/** A list row: dot, title, one line under it, and a short label at the end. One tap opens it. */
@Composable
fun ListRow(title: String, line: String, label: String, tone: Tone, glyph: String, onClick: () -> Unit) {
    val c = LocalLp.current
    Row(
        Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onClick).heightIn(min = 56.dp).padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Dot(toneColor(tone))
        Column(Modifier.weight(1f)) {
            Text("$glyph $title", fontSize = Type.body, fontWeight = FontWeight.Medium, color = c.ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (line.isNotBlank()) Text(line, fontSize = Type.small, color = c.ink3, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        if (label.isNotBlank()) Text(label, fontSize = Type.tiny, color = if (tone == Tone.Idle) c.ink3 else toneColor(tone), maxLines = 1)
    }
}

@Composable
fun Card(modifier: Modifier = Modifier, border: Color = LocalLp.current.line2, content: @Composable () -> Unit) {
    val c = LocalLp.current
    Box(modifier.clip(RoundedCornerShape(10.dp)).background(c.paper).border(1.dp, border, RoundedCornerShape(10.dp)).padding(12.dp)) { content() }
}

/** A bar under the top bar: a state that is not Live, with its one button. */
@Composable
fun Banner(text: String, action: String? = null, onAction: () -> Unit = {}) {
    val c = LocalLp.current
    Row(Modifier.fillMaxWidth().background(c.attnSoft).padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(text, Modifier.weight(1f).padding(vertical = 10.dp), fontSize = Type.small, color = c.attn)
        if (action != null) TextButton(onClick = onAction) { Text(action, fontSize = Type.small, color = c.attn, fontWeight = FontWeight.SemiBold) } else Spacer(Modifier.width(12.dp))
    }
}

@Composable
fun Muted(text: String, modifier: Modifier = Modifier) {
    Text(text, modifier, fontSize = Type.small, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

/** Short relative times, never seconds (the web's `ago`). */
fun ago(ms: Double?, now: Long = System.currentTimeMillis()): String {
    if (ms == null || ms <= 0) return ""
    val min = ((now - ms) / 60_000).toLong()
    return when {
        min < 1 -> "now"
        min < 60 -> "$min min ago"
        min < 60 * 24 -> "${min / 60} h ago"
        else -> "${min / (60 * 24)} d ago"
    }
}

/** How long something has lasted: "12 min", "3 h". */
fun since(ms: Double, now: Long = System.currentTimeMillis()): String {
    val min = ((now - ms) / 60_000).toLong().coerceAtLeast(0)
    return when {
        min < 1 -> "just started"
        min < 60 -> "$min min"
        min < 60 * 24 -> "${min / 60} h ${min % 60} min"
        else -> "${min / (60 * 24)} d"
    }
}

private val iconPaths = HashMap<String, List<Pair<IconPart, androidx.compose.ui.graphics.Path>>>()

/** A web icon (`ICONS`, the website's sprite) in the text color; decorative: the button or row names it. */
@Composable
fun LpIcon(name: String, modifier: Modifier = Modifier, size: androidx.compose.ui.unit.Dp = 18.dp, color: Color = LocalLp.current.ink3) {
    val parts = iconPaths.getOrPut(name) {
        (ICONS[name] ?: emptyList()).map { it to androidx.compose.ui.graphics.vector.PathParser().parsePathString(it.d).toPath() }
    }
    androidx.compose.foundation.Canvas(modifier.size(size).clearAndSetSemantics {}) {
        val k = this.size.minDimension / 16f
        scale(k, k, pivot = androidx.compose.ui.geometry.Offset.Zero) {
            for ((p, path) in parts) {
                if (p.fill) drawPath(path, color)
                if (p.stroke) drawPath(
                    path, color,
                    style = androidx.compose.ui.graphics.drawscope.Stroke(
                        width = p.width,
                        cap = if (p.round) androidx.compose.ui.graphics.StrokeCap.Round else androidx.compose.ui.graphics.StrokeCap.Butt,
                        join = androidx.compose.ui.graphics.StrokeJoin.Round,
                    ),
                )
            }
        }
    }
}

/** The web's `Count`: a small number pill; `needs` paints it amber (something waits for you). */
@Composable
fun CountPill(n: Int, needs: Boolean = false, modifier: Modifier = Modifier) {
    if (n <= 0) return
    val c = LocalLp.current
    Box(
        modifier.defaultMinSize(18.dp, 18.dp).clip(RoundedCornerShape(9.dp)).background(if (needs) c.attnSoft else c.sunk).padding(horizontal = 5.dp),
        contentAlignment = Alignment.Center,
    ) { Text(if (n > 99) "99+" else n.toString(), fontSize = Type.tiny, fontWeight = FontWeight.SemiBold, color = if (needs) c.attn else c.ink2, maxLines = 1) }
}

/** A row of a list of places or records: icon, label, a short state at the end, and a chevron (the web's `Place`). */
@Composable
fun PlaceRow(icon: String, label: String, state: String? = null, attn: Boolean = false, chevron: Boolean = true, onClick: () -> Unit) {
    val c = LocalLp.current
    Column {
        Row(
            Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onClick).heightIn(min = 48.dp).padding(horizontal = 16.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            LpIcon(icon)
            Text(label, Modifier.weight(1f), fontSize = Type.title, color = c.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (state != null) Text(state, fontSize = Type.body, color = if (attn) c.attn else c.ink3, fontWeight = if (attn) FontWeight.SemiBold else FontWeight.Normal, maxLines = 1)
            if (chevron) LpIcon("chev", Modifier.rotate(-90f), size = 14.dp)
        }
        HorizontalDivider(color = c.line2)
    }
}


package dev.launchpad.android.data

import dev.launchpad.android.gen.Predraft
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.put

// What the phone reviews before an owner click: Local PRs (web/src/features/predrafts), Suggestions
// (web/src/features/suggestions, web/src/lib/suggestionActions.ts) and their diffs. Pure: tested in ReviewTest.

// ------------------------------------------------------------------------------------------------ Local PRs

/** One file of a diff (web/src/components/diff/types.ts `DiffFile`). */
@Serializable
data class DiffFile(
    val filename: String = "",
    val previous_filename: String? = null,
    val status: String = "",
    val patch: String? = null,
    val additions: Double? = null,
    val deletions: Double? = null,
)

/** Another Local PR of the same change set. */
@Serializable
data class ChangeSetMember(
    val id: String = "",
    val title: String = "",
    val folder: String = "",
    val branch: String = "",
    val head: String? = null,
    val published_url: String? = null,
    val merged: Boolean = false,
)

/** Home's follow state of a published branch (web `FollowStatus`). */
@Serializable
data class FollowStatus(val url: String = "", val head: String? = null, val forwarded: String? = null, val behind: Boolean = false, val error: String? = null)

/** `GET /api/predrafts/{id}` (crates/core/src/predrafts.rs `detail`): the diff and the Local PR. */
@Serializable
data class LocalPrDetail(
    val predraft: Predraft = Predraft(),
    val status: String? = null,
    val github: FollowStatus? = null,
    val github_error: String? = null,
    val head: String? = null,
    val base: String? = null,
    val base_ahead: Double = 0.0,
    val commits: List<String> = emptyList(),
    val files: List<DiffFile> = emptyList(),
    val project_id: String? = null,
    val default_remote_branch: String = "",
    val project_missing: Boolean = false,
    val change_set: List<ChangeSetMember> = emptyList(),
)

/** Agent states during which a Local PR's buttons wait (PredraftView `RUNNING`). */
val AGENT_RUNNING = setOf("starting", "working", "background", "in_terminal")

/** Where a Local PR stands (localPrState.ts `localPrStatus`): merged wins over published. */
fun localPrStatus(p: Predraft): String = when {
    p.archived -> "discarded"
    p.merged != null -> "merged"
    p.published_url != null -> "published"
    else -> "open"
}

/** The state word of the header ("Local PR · {state}"), as PredraftView computes it. */
fun localPrStateLabel(p: Predraft, agentStatus: String?): String = when (localPrStatus(p)) {
    "discarded" -> "Discarded"
    "merged" -> "Merged"
    "published" -> "Published"
    else -> when {
        agentStatus in AGENT_RUNNING -> "Agent working"
        agentStatus == "waiting" -> "Ready for review"
        agentStatus == "error" || agentStatus == "interrupted" -> "Agent needs attention"
        else -> "Local review"
    }
}

/** One line on a published Local PR (localPrState.ts `publishedText`). */
fun publishedText(p: Predraft): String = when {
    p.merged != null -> "New commits on this branch need a new Local PR."
    p.linked_at != null -> "Opened outside Launchpad and linked here: Home does not push this branch to it."
    else -> "New commits of agents on this branch reach the pull request through Home."
}

/** Publish's confirmation (PredraftView `publishButton`). */
fun publishConsequence(head: String?, remote: String, fork: Boolean, draft: Boolean): String =
    "Home pushes the reviewed commit ${head?.take(8) ?: ""} as ${remote.trim()} to ${if (fork) "your fork" else "origin"} and creates ${if (draft) "a GitHub draft" else "a"} PR on GitHub."

/** Merge's confirmation (PredraftView `mergeButton`). */
fun mergeConsequence(base: String): String =
    "Home pushes the reviewed commit to $base on the folder's remote, then fast-forwards $base on Home; if the remote refuses the push, nothing is merged. If $base moved, ask the agent to rebase first."

// ------------------------------------------------------------------------------------------------ Diffs

enum class DiffKind { Hunk, Add, Del, Context, Meta }

/** One line of a unified diff, with its line numbers on the old and new side. */
data class DiffLine(val kind: DiffKind, val text: String, val old: Int?, val new: Int?)

private val HUNK = Regex("""^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@""")

/** Splits a file's patch (hunks only, as Home serves them) into lines with their numbers. */
fun parsePatch(patch: String): List<DiffLine> {
    val out = ArrayList<DiffLine>()
    var old = 0
    var new = 0
    for (raw in patch.removeSuffix("\n").split('\n')) {
        val line = raw.removeSuffix("\r")
        val hunk = HUNK.find(line)
        when {
            hunk != null -> {
                old = hunk.groupValues[1].toInt(); new = hunk.groupValues[2].toInt()
                out += DiffLine(DiffKind.Hunk, line, null, null)
            }
            line.startsWith("\\") -> out += DiffLine(DiffKind.Meta, line, null, null)
            line.startsWith("+") -> out += DiffLine(DiffKind.Add, line.substring(1), null, new++)
            line.startsWith("-") -> out += DiffLine(DiffKind.Del, line.substring(1), old++, null)
            line.startsWith(" ") || line.isEmpty() -> out += DiffLine(DiffKind.Context, line.removePrefix(" "), old++, new++)
            else -> out += DiffLine(DiffKind.Meta, line, null, null)
        }
    }
    return out
}

/** A patch larger than this is not drawn on the phone (the browser's virtualized view takes it). */
const val PATCH_LIMIT = 200_000

// ------------------------------------------------------------------------------------------------ Suggestions

/** The target of a suggestion: a GitHub item, or a Local PR. */
data class SuggestionTargetInfo(val github: Boolean, val repo: String?, val number: Long?, val localPr: String?, val replyKind: String?, val replyId: Long?, val replyAuthor: String?, val replyUrl: String?)

fun targetOf(t: JsonElement): SuggestionTargetInfo {
    val o = t as? JsonObject
    val kind = o.str("kind")
    val reply = o.obj("reply_to")
    fun num(e: JsonElement?, k: String) = ((e as? JsonObject)?.get(k) as? JsonPrimitive)?.contentOrNull?.toDoubleOrNull()?.toLong()
    return SuggestionTargetInfo(
        github = kind == "git_hub", repo = o.str("repo"), number = num(o, "number"), localPr = if (kind == "predraft") o.str("id") else null,
        replyKind = reply.str("kind"), replyId = num(reply, "id"), replyAuthor = reply.str("author"), replyUrl = reply.str("url"),
    )
}

/** The github.com page of a GitHub suggestion's item (githubLinks.ts `suggestionItemUrl`). */
fun suggestionItemUrl(kind: String, t: SuggestionTargetInfo): String? {
    if (!t.github || t.repo == null || t.number == null || t.number <= 0) return null
    val parts = t.repo.split('/')
    if (parts.size != 2 || parts.any { it.isBlank() }) return null
    val pr = kind == "review" || t.replyKind == "review_comment"
    val anchor = when {
        t.replyId == null -> ""
        t.replyKind == "review_comment" -> "#discussion_r${t.replyId}"
        else -> "#issuecomment-${t.replyId}"
    }
    return "https://github.com/${parts[0]}/${parts[1]}/${if (pr) "pull" else "issues"}/${t.number}$anchor"
}

private fun JsonObject.strings(k: String): List<String> = (this[k] as? JsonArray)?.mapNotNull { (it as? JsonPrimitive)?.contentOrNull } ?: emptyList()

fun actionKind(a: JsonObject): String = a.str("kind") ?: ""

/** What an action does, in words (suggestionActions.ts `describeAction`). */
fun describeAction(a: JsonObject): String = when (actionKind(a)) {
    "close" -> when (a.str("reason")) {
        "completed" -> "close as completed"
        "not_planned" -> "close as not planned"
        "duplicate" -> "close as duplicate of #${(a["duplicate_of"] as? JsonPrimitive)?.contentOrNull?.toDoubleOrNull()?.toLong() ?: "?"}"
        else -> "close"
    }
    "reopen" -> "reopen"
    "request_reviewers" -> "request reviews from " + (a.strings("reviewers").map { "@$it" } + a.strings("team_reviewers").map { "team $it" }).joinToString(", ")
    "ready_for_review" -> "mark ready for review"
    "convert_to_draft" -> "convert to draft"
    "update_branch" -> "update the branch"
    else -> actionKind(a).replace('_', ' ')
}

private val RANK = mapOf("reopen" to 0, "update_branch" to 1, "convert_to_draft" to 2, "ready_for_review" to 2, "request_reviewers" to 3, "close" to 4)

/** The actions in the order Post runs them (reopen first, close last). */
fun ranked(list: List<JsonObject>): List<JsonObject> = list.sortedBy { RANK[actionKind(it)] ?: 5 }

/** "a, b and c". */
fun joined(parts: List<String>): String = if (parts.size < 2) parts.joinToString("") else parts.dropLast(1).joinToString(", ") + " and " + parts.last()

fun capitalized(s: String): String = s.replaceFirstChar { it.uppercaseChar() }

/** The button of a post (suggestionActions.ts `postButton`). */
fun postButton(base: String, actions: List<JsonObject>): String {
    val parts = ranked(actions).map { if (actionKind(it) == "request_reviewers") "request reviews" else describeAction(it) }
    return capitalized(joined(if (base.isNotEmpty()) listOf(base) + parts else parts)).ifEmpty { "Post" }
}

/** The reviewers the owner typed (`ana, @bo, org/core`): logins and team slugs (`parseReviewers`). */
fun parseReviewers(text: String): Pair<List<String>, List<String>> {
    val users = ArrayList<String>()
    val teams = ArrayList<String>()
    for (raw in text.split(Regex("[\\s,]+")).map { it.removePrefix("@") }.filter { it.isNotEmpty() }) {
        val slash = raw.indexOf('/')
        if (slash >= 0) teams += raw.substring(slash + 1) else users += raw
    }
    return users to teams
}

fun reviewersText(a: JsonObject): String = (a.strings("reviewers") + a.strings("team_reviewers").map { "team/$it" }).joinToString(", ")

fun requestReviewers(users: List<String>, teams: List<String>): JsonObject = buildJsonObject {
    put("kind", "request_reviewers")
    put("reviewers", buildJsonArray { users.forEach { add(JsonPrimitive(it)) } })
    put("team_reviewers", buildJsonArray { teams.forEach { add(JsonPrimitive(it)) } })
}

/** The actions the owner may tick: the agent's own, plus a close for a comment without one (Suggestions.tsx `actionOptions`). */
fun actionOptions(kind: String, github: Boolean, actions: List<JsonObject>): List<JsonObject> {
    if (!github) return emptyList()
    val extra = if (kind == "comment" && actions.none { actionKind(it) == "close" }) listOf(buildJsonObject { put("kind", "close"); put("reason", JsonNull); put("duplicate_of", JsonNull) }) else emptyList()
    return ranked(actions + extra)
}

/** What the card says, its Post button and its confirmation (Suggestions.tsx `SuggestionCard`). */
data class PostPlan(
    /** "Review · approve", "Actions only, no comment", "Note"; null: a comment or a reply. */
    val what: String?,
    /** The follow-ups after the text ("merge (squash)", "run CI", "close"). */
    val followup: List<String>,
    /** Post's label, also its confirm button. */
    val button: String,
    /** The confirmation text. */
    val consequence: String,
)

/** The listed confirmation of `suggestion.post` (crates/core/src/actions.rs). */
const val POST_CONFIRM = "Posts this to GitHub as you."

/**
 * The plan of a post. `merge` and `runCi` as the card shows them (merge only for an approving review), `actions` the
 * ticked ones (empty for a Local PR's note), `reply` whether it answers a comment.
 */
fun postPlan(kind: String, event: String, comments: Int, merge: String?, runCi: Boolean, actions: List<JsonObject>, reply: Boolean, local: Boolean): PostPlan {
    val onlyActions = kind == "action"
    val m = if (event == "APPROVE") merge else null
    val followup = listOfNotNull(if (m != null) "merge ($m)" else if (runCi) "run CI" else null) + actions.map(::describeAction)
    val what = when {
        kind == "review" -> "Review · " + when (event) { "APPROVE" -> "approve"; "REQUEST_CHANGES" -> "request changes"; else -> "comment" }
        onlyActions -> "Actions only, no comment"
        local -> "Note"
        else -> null
    }
    val base = when {
        kind == "review" -> (when {
            m != null -> "Approve and merge ($m)"
            event == "APPROVE" -> "Approve"
            event == "REQUEST_CHANGES" -> "Request changes"
            comments > 0 -> "Post review ($comments line ${if (comments == 1) "comment" else "comments"})"
            else -> "Post review"
        }) + if (runCi) " and run CI" else ""
        onlyActions -> ""
        reply -> "Post reply"
        else -> "Post comment"
    }
    val textPart = when {
        kind == "review" -> "Posts this review to GitHub as you"
        onlyActions -> "Launchpad does this on GitHub as you"
        else -> "Posts this comment to GitHub as you"
    }
    val then = listOfNotNull(
        if (m != null) "merges the pull request ($m) at the reviewed commit"
        else if (runCi) "approves the waiting GitHub Actions runs of the reviewed commit (the pull request's code runs in the repository's CI)" else null,
    ) + actions.map(::describeAction)
    val consequence = when {
        onlyActions -> "$textPart: ${joined(actions.map(::describeAction))}."
        then.isNotEmpty() -> "$textPart, then ${joined(then)}."
        else -> POST_CONFIRM
    }
    return PostPlan(what, followup, postButton(base, actions), consequence)
}

/** The toast after a post (Suggestions.tsx `posted`). */
fun postedToast(kind: String, local: Boolean, followup: List<String>): String = when {
    local -> "Suggestion saved to the Local PR notes"
    kind == "action" -> "Done on GitHub"
    else -> "${if (kind == "review") "Review" else "Comment"} posted" + if (followup.isNotEmpty()) " and " + joined(followup.map { if (it.startsWith("request reviews from ")) "reviews requested" else it }) else ""
}

/** The `place` of a line comment: `src/a.rs:10–12`, with "(removed line)" for the old side (LineComments.tsx). */
fun commentPlace(path: String, line: Long, startLine: Long?, side: String): String =
    "$path:${if (startLine != null) "$startLine–" else ""}$line${if (side == "LEFT") " (removed line)" else ""}"

package dev.launchpad.android.data

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ReviewTest {
    private fun a(json: String): JsonObject = LpJson.parseToJsonElement(json).jsonObject
    private val close = a("""{"kind":"close","reason":"not_planned","duplicate_of":null}""")
    private val reviewers = a("""{"kind":"request_reviewers","reviewers":["ana"],"team_reviewers":["core"]}""")
    private val reopen = a("""{"kind":"reopen"}""")

    @Test fun postButtonOrdersActionsAndNamesTheText() {
        assertEquals("Post comment and close as not planned", postButton("Post comment", listOf(close)))
        assertEquals("Reopen, request reviews and close as not planned", postButton("", listOf(close, reviewers, reopen)))
        assertEquals("Post", postButton("", emptyList()))
    }

    @Test fun planOfAComment() {
        val p = postPlan("comment", "", 0, null, false, emptyList(), reply = false, local = false)
        assertNull(p.what)
        assertEquals("Post comment", p.button)
        assertEquals("Posts this to GitHub as you.", p.consequence)
        val r = postPlan("comment", "", 0, null, false, listOf(close), reply = true, local = false)
        assertEquals("Post reply and close as not planned", r.button)
        assertEquals("Posts this comment to GitHub as you, then close as not planned.", r.consequence)
    }

    @Test fun planOfAReview() {
        val merge = postPlan("review", "APPROVE", 2, "squash", false, emptyList(), reply = false, local = false)
        assertEquals("Review · approve", merge.what)
        assertEquals("Approve and merge (squash)", merge.button)
        assertEquals("Posts this review to GitHub as you, then merges the pull request (squash) at the reviewed commit.", merge.consequence)
        // Merge only goes with an approving review.
        val comments = postPlan("review", "COMMENT", 1, "squash", true, emptyList(), reply = false, local = false)
        assertEquals("Post review (1 line comment) and run CI", comments.button)
        assertEquals(listOf("run CI"), comments.followup)
        assertEquals("Request changes", postPlan("review", "REQUEST_CHANGES", 3, null, false, emptyList(), false, false).button)
    }

    @Test fun planOfActionsOnly() {
        val p = postPlan("action", "", 0, null, false, listOf(reviewers), reply = false, local = false)
        assertEquals("Actions only, no comment", p.what)
        assertEquals("Request reviews", p.button)
        assertEquals("Launchpad does this on GitHub as you: request reviews from @ana, team core.", p.consequence)
        assertEquals("Done on GitHub", postedToast("action", false, p.followup))
        assertEquals("Comment posted and reviews requested", postedToast("comment", false, listOf(describeAction(reviewers))))
    }

    @Test fun reviewersAndOptions() {
        assertEquals(listOf("ana", "bo") to listOf("core"), parseReviewers("ana, @bo org/core"))
        assertEquals("ana, team/core", reviewersText(reviewers))
        assertEquals(listOf("close"), actionOptions("comment", true, emptyList()).map(::actionKind))
        assertEquals(emptyList<JsonObject>(), actionOptions("comment", false, emptyList()))
    }

    @Test fun suggestionUrls() {
        val t = targetOf(LpJson.parseToJsonElement("""{"kind":"git_hub","repo":"o/r","number":7,"reply_to":{"kind":"review_comment","id":9,"url":"u"}}"""))
        assertEquals("https://github.com/o/r/pull/7#discussion_r9", suggestionItemUrl("comment", t))
        val issue = targetOf(LpJson.parseToJsonElement("""{"kind":"git_hub","repo":"o/r","number":3}"""))
        assertEquals("https://github.com/o/r/issues/3", suggestionItemUrl("comment", issue))
        assertNull(suggestionItemUrl("comment", targetOf(LpJson.parseToJsonElement("""{"kind":"predraft","id":"x"}"""))))
    }

    @Test fun patchLinesKeepTheirNumbers() {
        val lines = parsePatch("@@ -10,3 +10,4 @@ fn x\n a\n-b\n+c\n+d\n e\n\\ No newline at end of file\n")
        assertEquals(listOf(DiffKind.Hunk, DiffKind.Context, DiffKind.Del, DiffKind.Add, DiffKind.Add, DiffKind.Context, DiffKind.Meta), lines.map { it.kind })
        assertEquals(DiffLine(DiffKind.Del, "b", 11, null), lines[2])
        assertEquals(DiffLine(DiffKind.Add, "d", null, 12), lines[4])
        assertEquals(DiffLine(DiffKind.Context, "e", 12, 13), lines[5])
    }

    @Test fun placeOfALineComment() {
        assertEquals("a.rs:10–12 (removed line)", commentPlace("a.rs", 12, 10, "LEFT"))
        assertEquals("a.rs:3", commentPlace("a.rs", 3, null, "RIGHT"))
    }
}

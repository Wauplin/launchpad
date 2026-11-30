package dev.launchpad.android.ui

import dev.launchpad.android.gen.MergeRequest
import dev.launchpad.android.gen.Session
import dev.launchpad.android.gen.TaskWorktree
import dev.launchpad.android.gen.WorktreeInfo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class BranchStateTest {
    private val done = Session(status = "waiting")
    private val t = TaskWorktree(id = "w", branch = "lp/x", base_branch = "main", primary = true, state = "active")
    private val w = WorktreeInfo(worktree = t, exists = true, ahead = 2.0, head = "abc")

    @Test
    fun safeOnlyWhenDoneSavedAndClean() {
        val b = branchState(done, listOf(w))
        assertTrue(b.safe)
        assertEquals("2 commits ahead of main", b.facts)
        assertFalse(branchState(Session(status = "working"), listOf(w)).safe)
        assertFalse(branchState(done, listOf(w.copy(behind = 1.0))).safe)
        assertFalse(branchState(done, listOf(w.copy(dirty_files = 1.0))).safe)
        assertFalse(branchState(done, listOf(w.copy(worktree = t.copy(predraft_id = "p")))).safe)
    }

    @Test
    fun aStoppedMergeIsFixNotMerge() {
        val b = branchState(done, listOf(w.copy(worktree = t.copy(merge = MergeRequest(phase = "conflict", reason = "base moved")))))
        assertTrue(b.stopped)
        assertFalse(b.safe)
        assertEquals("base moved", b.reason)
        assertFalse(branchState(done, listOf(w.copy(worktree = t.copy(merge = MergeRequest(phase = "waiting"))))).stopped)
    }
}

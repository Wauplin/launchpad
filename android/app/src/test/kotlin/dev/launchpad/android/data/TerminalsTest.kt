package dev.launchpad.android.data

import dev.launchpad.android.gen.TerminalInfo
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TerminalsTest {
    @Test
    fun stickyCtrlMapsLettersAndPunctuationOnly() {
        assertEquals("\u0003", TerminalKeys.ctrl("c"))
        assertEquals("\u0003", TerminalKeys.ctrl("C"))
        assertEquals("\u0000", TerminalKeys.ctrl("@"))
        assertEquals("\u001b", TerminalKeys.ctrl("["))
        assertEquals("\u001c", TerminalKeys.ctrl("\\"))
        assertEquals("\u001f", TerminalKeys.ctrl("_"))
        assertNull(TerminalKeys.ctrl("1"))
        assertNull(TerminalKeys.ctrl("ab"))
        assertNull(TerminalKeys.ctrl("\t"))
        assertNull(TerminalKeys.ctrl("é"))
    }

    @Test
    fun arrowsFollowTheCursorKeyMode() {
        assertEquals("\u001b[A", TerminalKeys.arrow('A', applicationCursor = false))
        assertEquals("\u001bOD", TerminalKeys.arrow('D', applicationCursor = true))
    }

    @Test
    fun inputIsSplitAt64KiB() {
        assertTrue(inputFrames(ByteArray(0)).isEmpty())
        val frames = inputFrames(ByteArray(64 * 1024 * 2 + 5) { it.toByte() })
        assertEquals(listOf(65536, 65536, 5), frames.map { it.size })
        assertEquals((65536 * 2).toByte(), frames[2][0])
        assertArrayEquals(byteArrayOf(0x1b, 0xff.toByte()), binaryFrame("\u001bÿ"))
    }

    @Test
    fun offsetIsUnknownUntilTheFirstSnapshot() {
        val o = TerminalOffset()
        o.data(10)
        assertEquals("", o.query())
        o.control(100)
        o.data(16384)
        o.data(5)
        assertEquals("?offset=16489", o.query())
        o.control(7)
        assertEquals("?offset=7", o.query())
    }

    @Test
    fun backoffDoublesUpTo10Seconds() {
        assertEquals(listOf(500L, 1000L, 2000L, 4000L, 8000L, 10_000L, 10_000L), (0..6).map(::reconnectDelay))
        assertEquals(10_000L, reconnectDelay(40))
    }

    @Test
    fun statusAndCloseConfirmation() {
        val shell = TerminalInfo(id = "1", kind = "shell", alive = true, busy = false, cwd = "/w/repo/")
        assertEquals("idle", terminalStatus(shell))
        assertFalse(closeNeedsConfirm(shell))
        assertTrue(closeNeedsConfirm(shell.copy(busy = null)))
        assertEquals("running a command", terminalStatus(shell.copy(busy = true)))
        assertEquals("running", terminalStatus(shell.copy(kind = "tui", busy = null)))
        assertEquals("exited 2", terminalStatus(shell.copy(alive = false, exit_code = 2.0)))
        assertEquals("exited", terminalStatus(shell.copy(alive = false)))
        assertEquals("repo", terminalName(shell))
    }
}

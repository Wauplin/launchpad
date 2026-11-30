package dev.launchpad.android.data

import android.content.Context
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.KSerializer
import java.io.File
import java.security.MessageDigest

/**
 * The persistent cache: one JSON or text file per key, in a folder of its own for each Home and account
 * ([scope]), so a cold start draws at once and data of one Home never shows for another. Keys name their workspace
 * when they belong to one (`threads-<ws>`, `topics-<ws>`…). Drafts (`draft-…`) live here too and survive restarts
 * and upgrades. Bounded: past [MAX_FILES] files, the oldest reads that are not drafts go. Wiped at sign-out and when
 * the device is removed.
 */
class Cache(context: Context) {
    private val root = File(context.filesDir, "cache-v1").apply { mkdirs() }
    @Volatile private var dir: File = root
    private var writes = 0

    /** The folder of one Home and account; files an older app left at the root move into it (its drafts included). */
    fun scope(origin: String, account: String) {
        if (origin.isEmpty()) return
        val next = File(root, scopeName(origin, account)).apply { mkdirs() }
        // Once: the flat files of the app before scopes (its drafts). Later, nothing is ever written at the root.
        val migrated = File(root, ".scoped")
        if (!migrated.exists()) {
            root.listFiles()?.filter { it.isFile && !it.name.startsWith(".") }?.forEach { it.renameTo(File(next, it.name)) }
            runCatching { migrated.createNewFile() }
        }
        dir = next
    }

    private fun file(key: String) = File(dir, key.replace(Regex("[^A-Za-z0-9._-]"), "_") + ".json")

    fun <T> read(key: String, serializer: KSerializer<T>): T? =
        runCatching { LpJson.decodeFromString(serializer, file(key).readText()) }.getOrNull()

    suspend fun <T> write(key: String, serializer: KSerializer<T>, value: T) = writeText(key, LpJson.encodeToString(serializer, value))

    fun readText(key: String): String? = runCatching { file(key).readText() }.getOrNull()

    suspend fun writeText(key: String, text: String) = withContext(Dispatchers.IO) {
        // Not linked (signed out, or a fetch that ends after sign-out): nothing is kept.
        if (dir == root) return@withContext
        runCatching {
            val target = file(key)
            val tmp = File(target.parentFile, target.name + ".tmp")
            tmp.writeText(text)
            tmp.renameTo(target)
        }
        if (++writes % 50 == 0) trim()
        Unit
    }

    /** Keeps the newest reads; drafts are never trimmed. */
    private fun trim() {
        val files = dir.listFiles()?.filter { it.isFile && !it.name.startsWith("draft-") } ?: return
        if (files.size <= MAX_FILES) return
        files.sortedBy { it.lastModified() }.take(files.size - MAX_FILES).forEach { it.delete() }
    }

    /** Sign out or a removed device: every Home's folder goes. */
    suspend fun wipe() = withContext(Dispatchers.IO) {
        dir = root
        root.listFiles()?.filter { it.name != ".scoped" }?.forEach { it.deleteRecursively() }
        Unit
    }

    companion object {
        const val MAX_FILES = 400

        fun scopeName(origin: String, account: String): String =
            MessageDigest.getInstance("SHA-256").digest("$origin\n$account".toByteArray()).take(8).joinToString("") { "%02x".format(it) }
    }
}

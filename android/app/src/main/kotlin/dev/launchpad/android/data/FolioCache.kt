package dev.launchpad.android.data

import dev.launchpad.android.Graph
import kotlinx.serialization.Serializable
import java.io.File

/** Where the owner stopped reading a folio: the page, the heading at the top of the screen (an id that survives new revs) and the rev it was read at. */
@Serializable
data class FolioPosition(val page: String? = null, val anchor: String? = null, val rev: Int = 0)

/**
 * The folio reader's reading positions, in the scoped cache (the folio itself is cached there too, as
 * `folio-<ws>-<slug>`, so it opens offline at the last rev read). Wiped with the cache.
 */
object FolioCache {
    private fun key(ws: String, slug: String) = "folio-position-$ws-$slug"

    fun position(ws: String, slug: String): FolioPosition =
        Graph.cache.read(key(ws, slug), FolioPosition.serializer()) ?: FolioPosition()

    suspend fun setPosition(ws: String, slug: String, position: FolioPosition) =
        Graph.cache.write(key(ws, slug), FolioPosition.serializer(), position)

    /** Sign out: also the embedded reader's copies an older app kept. */
    fun wipe() {
        runCatching { File(Graph.context.filesDir, "folio-cache-v1").deleteRecursively() }
    }
}

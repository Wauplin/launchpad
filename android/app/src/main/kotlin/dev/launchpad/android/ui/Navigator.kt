package dev.launchpad.android.ui

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.launchpad.android.Graph

/** The bottom tabs of the phone web shell (web/src/mobile/MobileShell.tsx), in its order. */
enum class Tab(val label: String) { Today("Today"), Chats("Chats"), Agents("Agents"), More("More") }

/**
 * A page above a tab's root. To add one: a class here, its tab in [tabOf], its composable in `Shell`'s `when`, and
 * its web page in [webPath] (the matrix in android/PARITY.md lists each).
 */
sealed interface Route {
    /** A bot's thread (`/bots/<id>?thread=`). */
    data class Conversation(val botId: String, val thread: String, val title: String = "") : Route
    /** A bot channel or DM (`/channels/<id>`). */
    data class ChannelChat(val channelId: String, val title: String = "") : Route
    /** Chats → New chat (`/chats?view=start`): a bot to start a thread with (`botId`: already picked, from a task's Send to). */
    data class NewChat(val botId: String? = null) : Route
    /** An agent (`/agents?session=`). */
    data class Agent(val sessionId: String, val title: String = "") : Route
    /** The launch composer (the web's Composer sheet), with text and files shared from another app. */
    data class Composer(val text: String = "", val uris: List<Uri> = emptyList(), val projectId: String? = null) : Route
    data object Folios : Route
    data class FolioReader(val slug: String, val title: String = "", val page: String? = null) : Route
    data object Schedules : Route
    data object Folders : Route
    data class Folder(val id: String, val title: String = "") : Route
    /** A folder's Files (`/projects/<id>/code`): read-only. */
    data class Files(val projectId: String, val title: String = "") : Route
    data object Tasks : Route
    /** A task (`/tasks/T-12`): `id` is its short ID. */
    data class Task(val id: String, val title: String = "") : Route
    data object Topics : Route
    data class Topic(val id: String, val title: String = "") : Route
    data object Knowledge : Route
    data class KnowledgeNote(val path: String) : Route
    data object Terminals : Route
    /** One terminal: its emulator and key bar (the phone web shows the active one on `/terminals`). */
    data class Terminal(val id: String, val title: String = "") : Route
    data object Settings : Route
    data object Setup : Route
    data object ThisPhone : Route
    /** A Local PR (`/predrafts/<id>`). */
    data class LocalPr(val id: String, val title: String = "") : Route
    /** Settings pages drawn natively (web/src/features/settings/). */
    data object WorkspaceSettings : Route
    data object Presets : Route
    data object Runners : Route
    data object Usage : Route
    data object Profiles : Route
    data object Connections : Route
    /** A page the app does not render (a Local PR, Files, a settings page Home keeps from devices): it opens in the browser. */
    data class Browser(val path: String, val title: String) : Route
}

/** The tab a page belongs to (the web's `pageTitle` and `MORE_PLACES`). */
fun tabOf(route: Route): Tab = when (route) {
    is Route.Conversation, is Route.ChannelChat, is Route.NewChat -> Tab.Chats
    is Route.Agent, is Route.Composer -> Tab.Agents
    is Route.Browser, is Route.LocalPr -> Tab.Today
    else -> Tab.More
}

/** The list a page opened from outside has under it (web/src/mobile/back.ts `parentOf`). */
private fun parentOf(route: Route): Route? = when (route) {
    is Route.FolioReader -> Route.Folios
    is Route.Folder -> Route.Folders
    is Route.Files -> Route.Folder(route.projectId, route.title)
    is Route.Task -> Route.Tasks
    is Route.Topic -> Route.Topics
    is Route.KnowledgeNote -> Route.Knowledge
    is Route.Terminal -> Route.Terminals
    Route.ThisPhone, Route.WorkspaceSettings, Route.Presets, Route.Runners, Route.Usage, Route.Profiles, Route.Connections -> Route.Settings
    else -> null
}

/** What another app shared into Launchpad: it opens the launch composer (the web's `share_text` intent). */
data class Shared(val text: String, val uris: List<Uri>)

/**
 * The back stack of the phone shell (web/src/mobile/back.ts): one tab at a time, pages above it. A tab tap replaces
 * the pages above the root, so Back from any tab's root returns to Today, then leaves the app. A second tap on Chats
 * reopens the last chat. A link or a notification opens its page with its list under it and Today under that.
 */
class Navigator {
    val stack = mutableStateListOf<Route>()
    var tab by mutableStateOf(Tab.Today)
    /** Today: the card a link or a notification names (`/?card=`), opened and scrolled to. */
    var card by mutableStateOf<String?>(null)
    /** The Go to a link or ID dialog (More). */
    var goTo by mutableStateOf(false)
    /** The workspace sheet. */
    var workspaces by mutableStateOf(false)
    private var lastChat: Route? = null
    private var lastChatWorkspace = ""

    val top: Route? get() = stack.lastOrNull()

    fun open(route: Route) {
        if (route is Route.Conversation || route is Route.ChannelChat) { lastChat = route; lastChatWorkspace = Graph.repo.workspaceId.value }
        if (stack.lastOrNull() != route) stack.add(route)
    }

    /** A tab tap. True when it did something. */
    fun select(t: Tab) {
        if (t == Tab.Chats && tab == Tab.Chats && stack.isEmpty()) {
            // Only a chat of the workspace shown (the web checks the same).
            lastChat?.takeIf { lastChatWorkspace == Graph.repo.workspaceId.value }?.let { open(it); return }
        }
        tab = t
        stack.clear()
    }

    /** A notification or a link: its page with its list under it, on its tab. */
    fun openFromOutside(route: Route) {
        stack.clear()
        tab = tabOf(route)
        parentOf(route)?.let { stack.add(it) }
        open(route)
    }

    /** A Today card (`/?card=`). */
    fun openCard(id: String) {
        stack.clear()
        tab = Tab.Today
        card = id
    }

    /** False: nothing left to close, the app leaves. */
    fun back(): Boolean {
        when {
            goTo -> goTo = false
            workspaces -> workspaces = false
            stack.isNotEmpty() -> stack.removeAt(stack.lastIndex)
            tab != Tab.Today -> tab = Tab.Today
            else -> return false
        }
        return true
    }

    /** Replaces the top page (a page that became another, such as a new chat that became its thread). */
    fun replace(route: Route) {
        if (stack.isNotEmpty()) stack.removeAt(stack.lastIndex)
        open(route)
    }

    fun reset() {
        stack.clear()
        tab = Tab.Today
        card = null
        goTo = false
        workspaces = false
        lastChat = null
    }
}

/** The web app's page of a route (web/src/app/router.tsx), for ↗ and the parity matrix. */
fun webPath(route: Route?, workspace: String, tab: Tab = Tab.Today): String {
    val ws = Uri.encode(workspace)
    fun e(s: String) = Uri.encode(s)
    return when (route) {
        is Route.Conversation -> "/bots/${e(route.botId)}?thread=${e(route.thread)}&ws=$ws"
        is Route.ChannelChat -> "/channels/${e(route.channelId)}?ws=$ws"
        is Route.NewChat -> route.botId?.let { "/bots/${e(it)}?thread=new&ws=$ws" } ?: "/chats?view=start&ws=$ws"
        is Route.Agent -> "/agents?session=${e(route.sessionId)}&ws=$ws"
        is Route.Composer -> "/agents?ws=$ws"
        Route.Folios -> "/folios?ws=$ws"
        is Route.FolioReader -> "/folios/${e(route.slug)}?ws=$ws" + (route.page?.let { "&page=${e(it)}" } ?: "")
        Route.Schedules -> "/schedules?ws=$ws"
        Route.Folders -> "/projects?ws=$ws"
        is Route.Folder -> "/projects/${e(route.id)}?ws=$ws"
        is Route.Files -> "/projects/${e(route.projectId)}/code?ws=$ws"
        Route.Tasks -> "/tasks?ws=$ws"
        is Route.Task -> "/tasks/${e(route.id)}?ws=$ws"
        Route.Topics -> "/topics?ws=$ws"
        is Route.Topic -> "/topics/${e(route.id)}?ws=$ws"
        Route.Knowledge -> "/knowledge?ws=$ws"
        is Route.KnowledgeNote -> "/knowledge?note=${e(route.path)}&ws=$ws"
        Route.Terminals, is Route.Terminal -> "/terminals?ws=$ws"
        Route.Settings -> "/settings?ws=$ws"
        Route.Setup -> "/setup?ws=$ws"
        Route.ThisPhone -> "/settings/devices?ws=$ws"
        is Route.LocalPr -> "/predrafts/${e(route.id)}?ws=$ws"
        Route.WorkspaceSettings -> "/settings/workspace?ws=$ws"
        Route.Presets -> "/settings/presets?ws=$ws"
        Route.Runners -> "/settings/runners?ws=$ws"
        Route.Usage -> "/settings/usage?ws=$ws"
        Route.Profiles -> "/settings/profiles?ws=$ws"
        Route.Connections -> "/settings/connections?ws=$ws"
        is Route.Browser -> route.path
        null -> when (tab) {
            Tab.Today -> "/?ws=$ws"
            Tab.Chats -> "/chats?ws=$ws"
            Tab.Agents -> "/agents?ws=$ws"
            Tab.More -> "/more?ws=$ws"
        }
    }
}

/** ↗: opens Home's page in the browser (signed in there as a browser), for the pages the app does not render. */
fun openInBrowser(context: Context, path: String) {
    val origin = Graph.store.link.value.origin
    if (origin.isEmpty()) return
    runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(origin + path)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
        .onFailure { Graph.toast("No browser to open this page") }
}

# Android ↔ phone web parity matrix

The phone website (`web/src/mobile/`, the features it renders with `usePhone()`) defines the Android app's layout, navigation, labels and actions (folio `android-mobile-web-parity`). This file maps each phone web route, state and action to its Android status. Update it in the same commit as any change to a phone web page or to the app, so parity can be checked before a release.

Status words: **Native** (drawn in Compose, same behavior), **Partial** (native, with the listed gaps), **↗ Browser** (opens the exact web page in the browser, signed in there), **Missing** (not available on Android yet).

Based on source inspection of `web/` at `fd68fb7d`. Nothing below was checked on a device: see [Verification](#verification).

## Shell (`web/src/mobile/MobileShell.tsx`, `back.ts`, `PhoneHeader.tsx`)

| Web | Android | Status |
| --- | --- | --- |
| Bottom tabs Today · Chats · Agents · More, web icons, counts (Today: waiting items; Chats: chats that need you; Agents: running; More: failed routines) | `ui/Shell.kt` `TabBar`, icons from the web sprite (`ui/Icons.kt`, `scripts/gen_icons.py`) | Native |
| Tab tap replaces the pages above the tab; Back from a root tab returns to Today, then leaves | `ui/Navigator.kt` `select`, `back` | Native |
| Second tap on Chats reopens the last chat | `Navigator.select` (`lastChat`) | Native |
| Tabs hide while the keyboard is up | `Shell` (`WindowInsets.isImeVisible`) | Native |
| Section bar: workspace button with the other workspaces' waiting count, centered section title, page end buttons, status | `SectionBar`, `TabEnd`, `StatusButton` | Native |
| Detail bar (`PhoneBar`): ‹, title on two lines, ⋯, status only while it warns | `ScreenBar` (`ui/Components.kt`) | Native |
| Workspace sheet: workspaces with their counts, current one checked, New workspace | `WorkspaceSheet` (`workspace.create`) | Native |
| Server status popover | `StatusButton`: state, Space, last data, Refresh now | Partial: no runner list or Home update details (↗ Settings → Home and runners) |
| Maintenance banner (Home updating) | `ConnectionBar` (Updating) | Native |
| Cold start on a link: Today, then the page's list, then the page | `Navigator.openFromOutside` (`parentOf`) | Native |
| Overlays own one Back entry (`useBackClose`) | Sheets, dialogs and menus close on Back (Compose `BackHandler`, Material sheets) | Native |
| Share target and launch intents (`launchIntents.ts`): shared text and files open the composer | `Links.handle` → `Route.Composer(text, uris)` | Native |
| Demo mode and tour (`?demo=1`, `data-tour`) | — | Missing (web only, by design) |
| Terminal dock kept mounted across pages | — | ↗ Browser (see Terminals) |

## Today (`/`, `features/today/TodayView.tsx`, `TodayRows.tsx`)

| Web | Android | Status |
| --- | --- | --- |
| Chips All · Answer · Review · Approve · Send · GitHub · Fix (shown when they have items) · Done | `ui/TodayScreen.kt` | Native |
| Headings before each kind under All, with counts | `Heading` | Native |
| Row: icon, title, meta (kind, age), tap to open details | `TodayRow` | Native |
| `/?card=<id>` opens and scrolls to a card (notifications, links) | `Navigator.openCard`, `TodayScreen` | Native |
| Done: what was handled in the last 30 days, with where it went | `DoneRow` | Native |
| Pull to refresh | `PullToRefreshBox` | Native |
| Question: options to answer in place, Reply | `ItemActions` (`session.answer`) | Native |
| Finished: Open, Seen (with Undo), Archive; Merge / Fix merge / Changes | Open, Seen, Archive native; Review Local PR ↗ | Partial: Merge, Fix merge and Changes ↗ Browser |
| Failed: Resume (`session.resume` continue_turn), Open, Seen, Archive | `ItemActions` | Native |
| Local PR: Review | ↗ `/predrafts/<id>` | ↗ Browser (diff review, Merge, Publish) |
| Proposal: Start / Send / Create…, Dismiss, Reply to a report, Mark read | `proposal.start`, `proposal.dismiss`, `proposal.reply` | Partial: the proposal card body (spec preview, Start all) ↗ Browser |
| Outbox message: Review, Send, Discard | ↗ card in the browser | ↗ Browser |
| Suggestion: Review, Post, Open on GitHub | ↗ card in the browser | ↗ Browser |
| Routine failed: Open | Opens Schedules | Native |
| Oracle failed: Open, Test, Pause, Mark read | Open (Schedules), Mark read (`oracle.mark-read`) | Partial: Test and Pause are on the oracle row in Schedules |
| Runner / Home update: Open | ↗ `/settings/runners` | ↗ Browser |
| Agent CLI update: Approve / Retry / Mark read, Skip this version | `cli-update.*` | Native |
| Channel ask: Reply in place, Open channel, Mark read | `channel.post`, `channel.read` | Native |

## Chats (`/chats`, `/bots/<id>`, `/channels/<id>`, `features/chats`, `features/bots`, `features/channels`)

| Web | Android | Status |
| --- | --- | --- |
| Chats list by state (Needs you, Unread, Running, Quota paused, Sleeping, Failed, Done, Channels), newest first, collapsible groups | `ui/Lists.kt` `ChatsScreen` | Native |
| New chat (`/chats?view=start`): pick a bot, first message starts a thread; starters | `NewChatScreen` | Native |
| New channel (`/chats?new=channel`) | — | ↗ Browser |
| Bot thread: messages, Markdown, attachments, questions, Send, draft kept | `ConversationScreen` (existing, kept) | Native |
| Thread menu: Trace, Rename thread, Archive thread, Bot settings | `ConversationScreen` (`bot.thread-rename`, `bot.thread-archive`) | Partial: Bot settings, pins and Auto title ↗ Browser |
| Bot settings (`/bots/<id>/settings`) | ↗ | ↗ Browser |
| Channel / DM: messages, load earlier, reply, mark read | `ChannelScreen` (existing, kept) | Native |
| Channel settings, members, modes, pause, mute, scheduled posts | ↗ | ↗ Browser |
| Chat search | — | Missing |

## Agents (`/agents`, `?session=`, `features/agents`)

| Web | Android | Status |
| --- | --- | --- |
| Groups Needs you · Running · Quota paused · Sleeping · Done · Stopped · Interrupted · Failed · In terminal · Archived (Show more) | `AgentsScreen` | Native |
| Search chip (titles, prompts, last message) | `AgentsScreen` | Partial: searches loaded sessions, not message text on Home (`/api/chat-search`) |
| Topic filter chip | `AgentsScreen` (`/api/topics`) | Native |
| Select sessions to add to a topic | — | Missing |
| Archive old Done, Archive automation threads | — | ↗ Browser |
| New agent (LaunchButton) → composer | Bar button → `LaunchComposer` | Native |
| Session page: Summary and Trace tabs, live tail, Reply, answer questions, Stop | `AgentScreen` (existing, kept) | Native |
| Session menu: Mark unread, Resume, Resume on subscription, Rename, Archive, Unarchive | `AgentScreen` | Native |
| Changes, Git panel, worktrees, Merge, processes, subagents, follow-ups, model and permission changes | ↗ `?view=changes` | ↗ Browser |

## Launch composer (`features/launch/Composer.tsx`)

| Web | Android | Status |
| --- | --- | --- |
| Prompt with draft kept, attachments | `LaunchComposer` (draft `composer-<ws>`) | Native |
| Folder, When done (Keep, Local PR, Merge, Draft PR, Open PR, Read-only), Profile, Permissions, Model, Effort, presets | `LaunchComposer` | Partial: Model and Effort are free text (no model list), no Provider |
| Run in / From (branch, worktree, Local PR, PR), Into, Runner, Tools, Cost limit, context (refs, files, traces, topics, folios, skills) | — | ↗ Browser (More ↗) |
| Paid usage | Always off | Native (never remembered) |
| Launch now | `POST /api/sessions` with an idempotency key, never repeated after an uncertain answer | Native |
| Start later, Repeat on a schedule | — | ↗ Browser |

## More (`/more`, `mobile/MoreView.tsx`)

| Web place | Android | Status |
| --- | --- | --- |
| Schedules (failed count) | `SchedulesScreen`: Routines (Run now, Pause/Resume), Launches (Start now, Cancel), Oracles (Test now, Pause/Resume) | Partial: routine, launch and oracle editors, history and versions ↗ Browser |
| Folders | `FoldersScreen`, `FolderScreen` (details, its agents, Launch here) | Partial: Add folder, folder settings and Files ↗ Browser |
| Folios (unsent count) | `FoliosScreen` (Active, Archived through `?archived=true`) | Partial: Shared tab ↗ Browser |
| Topics | `TopicsScreen` (New topic), `TopicScreen` (sessions, Rename, Delete) | Native |
| Knowledge (new count) | `KnowledgeScreen` (notes, Mark seen up to the newest change), `KnowledgeNoteScreen` (Markdown, `[[links]]`) | Partial: editing, history, search, memories ↗ Browser |
| Terminals (Home only) | `TerminalsScreen`: list, Close; typing ↗ | Partial: terminal input and streaming ↗ Browser (D-TERM) |
| Go to a link or ID | `GoToDialog` → `/api/refs/resolve` | Native |
| Settings | `SettingsScreen`: Appearance (device-local theme), This phone (notifications, updates, sign out) | Partial: Workspace, Presets, GitHub, Profiles, Usage, Runners, Credentials, Slack, Connections and Devices ↗ Browser (Devices is closed to device clients by Home) |
| Finish setup (steps left) | `SetupScreen` (`/api/setup/checklist`), shown when steps are left | Partial: each step ↗ Browser |

## Folios (`/folios/<slug>`, `features/folios/FolioReader.tsx`, `render.tsx`)

| Web | Android | Status |
| --- | --- | --- |
| Pages (front matter `pages:`), page links `jobs.md#id`, links to other folios | `FolioScreen` page chips, `LocalLinkHandler` | Native |
| Markdown, images from the folio (`raw`) | `Markdown` with `LocalImageBase` | Native |
| Containers callout, hero, cards, columns, tabs, details, scope | `ContainerView` | Native |
| Tables read their CSV `src` too. Typed blocks roadmap, findings, decision, options, decisions, status, timeline, steps, checklist, metrics, table, prompt, sources | `FenceView` (YAML through snakeyaml-engine) | Native |
| Chart (bar, line; rows or a CSV `src`) | `ChartView` (Canvas) | Partial: bar and line only |
| Mermaid | Source and "See the diagram ↗" | ↗ Browser (D-MERMAID) |
| Sketch (HTML in a sandboxed frame, kit classes, data API) | `SketchView`: sandboxed WebView, the kit and theme, no network, no bridge; `folio.data` refuses | Partial (D-SKETCH) |
| Marks: verdicts (Do, Later, Won't, Discuss), choices, ticks, comments with quote | `VerdictRow`, `Decision`, `Checklist`, `CommentDialog` (`folio.mark`) | Partial: comments target headings, blocks and items, not a selected text range |
| Comments panel: replies, Resolve / Reopen, Delete an unsent one, jump to target | `CommentsPanel` | Native |
| Send feedback: note, recipients (`targets`), New chat with a bot | `SendPanel` (`folio.send-feedback`) | Native |
| Ask the author to fix, Ask about the folio | — | Missing |
| Versions, revs, problems, share, archive, delete | ⋯ → ↗ | ↗ Browser |
| Reading position | Page and heading id per folio, with its rev (`FolioCache`) | Native |
| Offline | The last folio read opens from the cache, marked as a saved copy; marking needs Home | Native |

## Cache, drafts and writes

| Rule (parity folio) | Android | Status |
| --- | --- | --- |
| Persistent cache keyed by Home, account and workspace | `data/Cache.kt`: one folder per Home and account; workspace keys inside | Native |
| Bounded | `Cache.MAX_FILES` (400 reads, oldest trimmed; drafts never) | Native |
| Cached reads first, refresh on foreground and reconnect, invalidate on Home events | `Repository` (lists), `rememberRead` (pages, refetch on their bus topic), `stream.resync` | Native |
| Show stale or unavailable data | `ConnectionBar`, `StatusButton` (amber while refreshing), `ReadState`, folio "saved copy" | Native |
| Clear scoped data on sign-out or revocation | `Graph.forget` → `Cache.wipe`, `FolioCache.wipe` | Native |
| Drafts survive restarts and upgrades | `draft-*` files; an upgrade moves the old flat cache into the scope folder | Native |
| Server actions need a live connection; uncertain writes are never retried automatically | `HomeClient.write`, `Sends` (idempotency keys, Uncertain state) | Native |

## Scope decisions

- **D-SKETCH**: sketches run in a WebView with JavaScript but no network, no file or content access and no bridge to the app; the folio data API (`folio.data`) is not available on the phone and answers so. A sketch that needs it works in the browser.
- **D-MERMAID**: Mermaid diagrams show their source; the drawn diagram is in the browser. A native Mermaid renderer is not worth its size for the phone.
- **D-TERM**: terminal input and streaming stay in the browser (its key bar and xterm); the app lists and closes terminals.
- **Browser hand-offs**: Local PR review, Merge and Publish, Outbox and Suggestion cards, Files, and the settings pages other than Appearance and This phone open their exact web page.

## Verification

What was checked for this matrix (2026-11-30): the app compiles (`:app:compileDebugKotlin`), `:app:assembleDebug` and `:app:assembleRelease` (R8, debug key) build, the `FolioDoc` unit tests pass, and the launcher icon was checked under circle, rounded square, squircle and teardrop masks and as a themed icon. Not checked: the release-gate walk on a signed APK (both themes, narrow screens, large text, keyboard, Back, offline restart, reconnect, notification links, upgrade over the installed app); it needs a phone and a Home.

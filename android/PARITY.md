# Android ↔ phone web parity matrix

The phone website (`web/src/mobile/`, the features it renders with `usePhone()`) defines the Android app's layout, navigation, labels and actions (folio `android-mobile-web-parity`). This file maps each phone web route, state and action to its Android status. Update it in the same commit as any change to a phone web page or to the app, so parity can be checked before a release.

Status words: **Native** (drawn in Compose, same behavior), **Partial** (native, with the listed gaps), **↗ Browser** (opens the exact web page in the browser, signed in there), **Missing** (not available on Android yet).

Based on source inspection of `web/` at `fd68fb7d`, extended at `d8dfb39`. Nothing below was checked on a device: see [Verification](#verification).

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
| Server status popover | `StatusButton`: state, Space, last data, Refresh now | Partial: no runner list or Home update details in the popover (they are in Settings → Home and runners) |
| Maintenance banner (Home updating) | `ConnectionBar` (Updating) | Native |
| Cold start on a link: Today, then the page's list, then the page | `Navigator.openFromOutside` (`parentOf`) | Native |
| Overlays own one Back entry (`useBackClose`) | Sheets, dialogs and menus close on Back (Compose `BackHandler`, Material sheets) | Native |
| Share target and launch intents (`launchIntents.ts`): shared text and files open the composer | `Links.handle` → `Route.Composer(text, uris)` | Native |
| Demo mode and tour (`?demo=1`, `data-tour`) | — | Missing (web only, by design) |
| Terminal dock kept mounted across pages | A terminal's socket lives while its page is open; it resumes from its offset when reopened | Partial (no dock across pages) |

## Today (`/`, `features/today/TodayView.tsx`, `TodayRows.tsx`)

| Web | Android | Status |
| --- | --- | --- |
| Chips All · Answer · Review · Approve · GitHub · Fix (shown when they have items) · Done | `ui/TodayScreen.kt` | Native |
| Headings before each kind under All, with counts | `Heading` | Native |
| Row: icon, title, meta (kind, age), tap to open details | `TodayRow` | Native |
| `/?card=<id>` opens and scrolls to a card (notifications, links) | `Navigator.openCard`, `TodayScreen` | Native |
| Done: what was handled in the last 30 days, with where it went | `DoneRow` | Native |
| Pull to refresh | `PullToRefreshBox` | Native |
| Clean up… (laptop header): Today cleanup preview, then `today.cleanup` | — | ↗ Browser |
| Question: options to answer in place, Reply | `ItemActions` (`session.answer`) | Native |
| Finished: Open, Seen (with Undo), Archive; Merge / Fix merge / Changes | Open, Seen, Archive native; its Local PR opens the native Local PR page + `BranchActions`: the branch line, Merge (when safe from a card, `worktree.merge` at the head shown, the action's confirmation), Fix (`worktree.fix-merge`) when a merge stopped | Partial: Changes ↗ Browser |
| Failed: Resume (`session.resume` continue_turn), Open, Seen, Archive | `ItemActions` | Native |
| Local PR: Review | Opens `LocalPrScreen` (below) | Native |
| Proposal: Start / Send / Create…, Dismiss, Reply to a report, Mark read | `proposal.start`, `proposal.dismiss`, `proposal.reply` | Partial: the proposal card body (spec preview, Start all) ↗ Browser |
| Suggestion: Review expands the card: kind, body, line comments, edit (review type, After posting, remove line comments), action ticks the owner can untick, Post with the web's label and confirmation (`postPlan`), Discard, Open on GitHub, follow-up errors. A team-shared Suggestion's Shared with the team badge and Result not synced with Sync result (`suggestion.team-sync`) are web only for now | `SuggestionCard` (`ui/ReviewCards.kt`, `data/Review.kt`) | Native (unsaved edits stay on the phone); team sync ↗ Browser |
| Review request: Open | ↗ GitHub page | ↗ Browser |
| Routine failed: Open | Opens Schedules | Native |
| Oracle failed: Open, Test, Pause, Mark read | Open (Schedules), Mark read (`oracle.mark-read`) | Partial: Test and Pause are on the oracle row in Schedules |
| Runner / Home update: Open | Opens `RunnersScreen` | Native |
| Agent CLI update: Approve / Retry / Mark read, Skip this version | `cli-update.*` | Native |
| Channel ask: Reply in place, Open channel, Mark read | `channel.post`, `channel.read` | Native |

## Chats (`/chats`, `/bots/<id>`, `/channels/<id>`, `features/chats`, `features/bots`, `features/channels`)

| Web | Android | Status |
| --- | --- | --- |
| Chats list by state (Needs you, Unread, Running, Quota paused, Sleeping, Failed, Done, Channels), newest first, collapsible groups | `ui/Lists.kt` `ChatsScreen` | Native |
| GitHub item tag before a chat's title (`#N` and `+k`, from thread keys, attached references, items named in answers and `repo#N` topics; `ItemChip`) | — | Missing |
| New chat (`/chats?view=start`): pick a bot, first message starts a thread; starters | `NewChatScreen` | Native |
| New channel (`/chats?new=channel`) | — | ↗ Browser |
| Bot thread: messages, Markdown, attachments, questions, Send, draft kept | `ConversationScreen` (existing, kept) | Native |
| Short GitHub references (`owner/repo#N`) in messages link to github.com (`lib/githubRefs.ts`) | `shortRefs` in `ui/Markdown.kt` (`Markdown`, `LinkedText`) | Native |
| Thread menu: Trace, Rename thread, Archive thread, Bot settings | `ConversationScreen` (`bot.thread-rename`, `bot.thread-archive`) | Partial: Bot settings, pins and Auto title ↗ Browser |
| Bot settings (`/bots/<id>/settings`) | ↗ | ↗ Browser |
| Channel / DM: messages, load earlier, reply, mark read | `ChannelScreen` (existing, kept) | Native |
| Channel settings, members, modes, pause, mute, scheduled posts | ↗ | ↗ Browser |
| Search chip: titles, lines and participants here, message text on Home (`/api/sessions/search` for bot threads, `/api/chat-search` for channels), every match shown with collapsed sections opened | `ChatsScreen`, `rememberMessageSearch` | Native |

## Agents (`/agents`, `?session=`, `features/agents`)

| Web | Android | Status |
| --- | --- | --- |
| Groups Needs you · Running · Quota paused · Sleeping · Done · Stopped · Interrupted · Failed · In terminal · Archived (Show more) | `AgentsScreen` | Native |
| Search chip (titles, prompts, last message, and message text through `/api/sessions/search`) | `AgentsScreen` | Native |
| Topic filter chip | `AgentsScreen` (`/api/topics`) | Native |
| Select sessions (✓ chip), then Add to topic…: find a topic or Create “name” (`topic.create`, `topic.members`); the owner's tap | `AgentsScreen`, `TopicPickerSheet` | Native |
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
| Run in: a new worktree from the default branch or another branch; Into (its branches, `lp/` left out) | `RunInChoice`, `IntoChoice` (`ui/LaunchOptions.kt`, `/api/projects/<id>/branches`) | Partial: reusing an existing worktree or Local PR, and pushing to a detected PR ↗ Browser |
| Runner: Automatic, approved runners (offline or outdated ones listed, not selectable), Burst, with the web's hints | `RunnerChoice` (`/api/runners`, `/api/burst`) | Native |
| Tools: granted tools, MCP servers and Slack profiles, on by the workspace and folder defaults, switched for this launch (`tools_off`, `tools_on`); tools sending different tokens to one host exclude each other | `ToolsChoice` (`data/LaunchOptions.kt` is `toolDefaults.ts`) | Native |
| Cost limit, context (refs, files, traces, topics, folios, skills) | — | ↗ Browser (More ↗) |
| Paid usage | Always off | Native (never remembered) |
| Launch now | `POST /api/sessions` with an idempotency key, never repeated after an uncertain answer | Native |
| Launch ▾: Launch now, Start later… (after a delay, at a date and time, after agents reach states, when a quota resets; `POST /api/launch/schedules`), Repeat on a schedule… (presets, cron with its next runs, Run only if, Archive when done; `POST /api/launch/crons` in the phone's time zone) | `When` choice, `StartConditions`, `CronEditor` | Native (sent once; an unclear answer says to check Schedules) |

## Local PR (`/predrafts/<id>`, `features/predrafts/PredraftView.tsx`)

| Web | Android | Status |
| --- | --- | --- |
| Header: title, Local PR · state, branch → base, Open agent, Refresh | `ui/LocalPrScreen.kt` | Native |
| Tabs Description (Edit title and description), Changes (files, unified diffs), Commits | `LocalPrScreen` | Partial: no Viewed markers or View file; patches over 200 KB ↗ |
| Banners: published, merged, GitHub error, base moved, remote sync note, unfinished publication with Unlock; change set with Publish all | `LocalPrScreen` | Native |
| Publish (remote branch, GitHub draft, from my fork; "Push and create PR"), Merge ("Merge into {base}"), Link existing pull request, Discard (with Undo) | `LocalPrScreen` (the web's confirmations) | Native |
| Notes for the agent (line notes, a general note, Send N notes to agent) and the Local PR's suggestions (Add to local notes) | `LocalPrScreen`, `SuggestionCard` | Native (unsaved notes stay on the phone) |
| Launch agent (a Local PR without an agent) | — | ↗ Browser (the app's composer has no Local PR target) |

## More (`/more`, `mobile/MoreView.tsx`)

| Web place | Android | Status |
| --- | --- | --- |
| Tasks (`/tasks`, `/tasks/<T-n>`, `features/tasks/TasksView.tsx`): the shared todo list with quick add and a done checkbox per row, Done below; a task's title and notes as Markdown with the done checkbox, Edit (title and notes fields, Save, Cancel, the notes conflict choice), links (open, ×, + Add link reveals the field), Delete (confirmation), ⋯ Send to… (New agent, recent chats, New chat with a bot: opens the box with the task attached, never sends) and ⋯ Copy link (`task.*`) | `TasksScreen`, `TaskScreen` (`ui/TasksScreen.kt`; `lp:task/` links open it), `SendTaskDialog` | Partial: Send to… puts `lp:task/T-12` in the prompt or the chat's draft instead of a reference chip; Copy link copies the `lp:` ID; unsaved edits survive rotation, not leaving the page |
| A task as context: `#` picker and Add context → Task… in message boxes and the launch composer (`PromptField`, `TaskChoices`) | `TaskRefButton` (# in chat and agent message boxes and the launch composer) | Partial: inserts `lp:task/T-12` in the text (Home reads it as a reference), no chip |
| Schedules (failed count) | `SchedulesScreen`: Routines in alphabetical order (Run now, Pause/Resume), Launches (Start now, Cancel), Oracles (Test now, Pause/Resume) | Partial: routine, launch and oracle editors, history and versions ↗ Browser |
| Folders | `FoldersScreen`, `FolderScreen` (details, its agents, Launch here, Files) | Partial: Add folder and folder settings ↗ Browser |
| Files (`/projects/<id>/code`): source (checkout, worktrees, branches and tags), folders with Git changes, a file's text with line numbers, images; read-only | `ui/FilesScreen.kt` | Partial: search, commit diffs and syntax colors ↗ Browser (⋯ ↗) |
| Folios (unsent count) | `FoliosScreen` (Active, Archived through `?archived=true`) | Partial: Shared tab ↗ Browser |
| Topics | `TopicsScreen` (New topic), `TopicScreen` (sessions, Rename, Delete) | Native |
| Knowledge (new count) | `KnowledgeScreen` (notes, Mark seen up to the newest change), `KnowledgeNoteScreen` (Markdown, `[[links]]`) | Partial: editing, history, search, memories ↗ Browser |
| Terminals (Home only): this workspace's terminals with status, Close (the web's confirmation for TUIs and running commands) or Remove, Close all, New terminal (the folder menu of `/api/terminals/folders`) | `TerminalsScreen`, `NewShellSheet` (`ui/TerminalScreen.kt`) | Native |
| A terminal: live output and typing (reset/resume, acknowledgements, `?offset=` reconnect, size owner and Use this size), key bar (Tab, Esc, Ctrl, arrows, Copy, Paste, Clear, ^C, ^R, More), Restart here, exited banner | `TerminalScreen`, `TerminalLink` (OkHttp WebSocket), xterm.js in a sandboxed WebView (D-TERM) | Partial: links in the output are not tappable; no hardware-keyboard copy and paste shortcuts |
| Go to a link or ID | `GoToDialog` → `/api/refs/resolve` | Native |
| Settings: the phone's groups and row states (Workspace, Agents, Integrations, Machines, This device, Help, Setup) | `ui/SettingsScreen.kt` | Native (Devices left out: Home refuses it to device clients) |
| Settings → Workspace: name (`workspace.rename`), folders and bots, Delete (the web's texts; the last one cannot be deleted) | `WorkspaceSettingsScreen` | Partial: tool and MCP defaults, New bot ↗ |
| Settings → Presets: name, text, Bots, Agent composer, Move up/down, Delete, New preset (`settings.set`) | `PresetsScreen` | Native (Move up/down in ⋯) |
| Settings → Home and runners: Home update (Check, Update with "Then update the runners", Cancel), pending runners (Approve, Refuse), runners (badges, Remove, Update with progress, Check network), Agent CLI updates | `RunnersScreen` | Partial: Add a runner (its install command), Exit routes, Burst and Recall ↗ |
| Settings → Usage: month, Agents · Tokens · Cost, per day and per harness × profile, Codex API equivalent and coverage | `UsageScreen` | Native (read-only) |
| Settings → Profiles: list, default model and effort (`profile.set`) | `ProfilesScreen` | Partial: new profiles, environment, Logins, billing and limits ↗ |
| Settings → GitHub (with Team notes), Slack, Tools, Onboarding | ↗ | ↗ Browser (tokens stay out of the app) |
| Finish setup (steps left) | `SetupScreen` (`/api/setup/checklist`), shown when steps are left | Partial: each step ↗ Browser |

## Folios (`/folios/<slug>`, `features/folios/FolioReader.tsx`, `render.tsx`)

| Web | Android | Status |
| --- | --- | --- |
| Pages (front matter `pages:`), page links `jobs.md#id`, links to other folios | `FolioScreen` page chips, `LocalLinkHandler` | Native |
| Markdown, images from the folio (`raw`) | `Markdown` with `LocalImageBase` | Native |
| Containers callout, hero, cards, columns, tabs, details, scope | `ContainerView` | Native |
| Tables read their CSV `src` too. Typed blocks roadmap, findings, decision, options, decisions, status, timeline, steps, checklist, metrics, table, prompt, sources | `FenceView` (YAML through snakeyaml-engine) | Native |
| Chart (bar, line; rows or a CSV `src`) | `ChartView` (Canvas) | Partial: bar and line only |
| Mermaid (strict mode, dark or neutral theme; "This diagram cannot draw" with F702 and the source) | `MermaidDiagram` (`ui/FolioExtras.kt`): the website's Mermaid build from the APK's assets in a sandboxed WebView (D-MERMAID) | Native |
| Sketch (HTML in a sandboxed frame, kit classes, data API) | `SketchView`: sandboxed WebView, the kit and theme, no network; `folio.data` through `SketchBridge`, only the sketch's own prefix, the web's limits (D-SKETCH) | Native (render problems F701 are not reported from the phone) |
| Marks: verdicts (Do, Later, Won't, Discuss), choices, ticks, comments with quote | `VerdictRow`, `Decision`, `Checklist`, `CommentDialog` (`folio.mark`) | Native |
| Selected text: Comment (quote, prefix, suffix, on the closest block or heading) and Ask bot | Long-press a paragraph → `SelectTextPanel` (select the words), `CommentEditor` | Native (a long press opens the selection instead of the web's toolbar on any selection) |
| Comments panel: replies, Resolve / Reopen, Delete an unsent one, jump to target | `CommentsPanel` | Native |
| Send feedback: note, recipients (`targets`), New chat with a bot | `SendPanel` (`folio.send-feedback`) | Native |
| ⋯ Ask: a question to the folio's agent (its targets, or a new thread with a bot), with page, section and quote; Launch instead (`folio.ask`) | `AskPanel` | Native |
| ⋯ Problems: the check's problems of the rev, Ask the author to fix (`folio.ask-fix`, first target) | `ProblemsPanel` | Native |
| ⋯ Launch: a new agent with this folio as context | Composer with the folio's link | Partial: the link is in the prompt text, not a folio reference chip |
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

- **D-SKETCH**: sketches run in a WebView with JavaScript but no network and no file or content access. Their one bridge to the app is `folio.data` (`SketchBridge`), checked like the web reader (`refuseSketchCall`: the sketch's own key prefix, the key format, 64 KB values, 60 calls every 10 seconds) before the app calls the folio's data API.
- **D-MERMAID**: Mermaid diagrams are drawn by the website's own Mermaid (the version of `web/pnpm-lock.yaml`, fetched at build time by the `webAssets` Gradle task with its integrity checked, shipped in the APK's assets) in a WebView that loads only the app's assets, with one bridge for the height and the error.
- **D-TERM**: the terminal's socket, key bar and actions are native; the screen is the website's xterm.js (from the APK's assets, like Mermaid) in a WebView that loads nothing else, whose one bridge carries output in, keystrokes out, the fitted size and render acknowledgements.
- **Browser hand-offs**: the settings pages that handle tokens (GitHub, Slack, Tools, Profiles → Logins), adding a runner, Exit routes, Burst and Recall, a session's Changes and Git panel, Files search and commit diffs, channel and bot settings, and launch context chips open their exact web page. Every owner click the app does draw (Merge, Publish, Post, Send, Discard, Approve, Update) keeps the web's confirmation text and label, and a write whose answer never came is never repeated.

## Verification

What was checked (2026-11-30, at the commit that adds this text): the app compiles (`:app:compileDebugKotlin`), `:app:assembleDebug` and `:app:assembleRelease` (R8, debug key) build, the release APK holds the web bundles (`assets/web/`, `assets/terminal/`) and keeps the WebView bridges' methods, and the unit tests pass (32: `FolioDoc`, `FolioSketch`, `LaunchOptions`, `Review`, `Terminals`, `SettingsLogic`, `Files`, `BranchState`). The launcher icon was checked earlier under circle, rounded square, squircle and teardrop masks and as a themed icon. The request bodies of the new writes were compared with Home's Rust types (`NewCron`, `ScheduleRequest`, `LaunchDelay`, `CronCondition`, the folio data, ask and topic routes, the terminal WebSocket in `crates/server/src/terminals.rs`).

Not checked: nothing ran on a device or an emulator, so the release-gate walk on a signed APK is still open (both themes, narrow screens, large text, keyboard, Back, offline restart, reconnect, notification links, upgrade over the installed app), and so are the WebView parts (Mermaid drawing, sketch data calls, xterm.js input with the soft keyboard), and whether the Hugging Face Space edge accepts the Bearer token on the terminal WebSocket upgrade. They need a phone (or an emulator with hardware acceleration) and a Home on a Space: the app talks only to Space origins.

# Tasks

Tasks is a todo list you share with your agents, one per workspace. A task is a **title**, a **done checkbox**, optional free-form **notes** and an optional list of **links** (a Slack thread, a pull request). You and every agent or bot with propose access to the Launchpad CLI read and write the same list: add, edit, complete, reopen and delete.

Open **Tasks** in the laptop sidebar (under Today) or in **More** on the phone. Each task has a short ID that never changes (`T-12`), a link (`/tasks/T-12`) and a reference (`lp:task/T-12`) that works in **Go to**, in message boxes and in folios.

## The list

- **Add a task**: type its title in the field above the list and press Enter. The task appears at the top; nothing opens and the field keeps focus, so you can type several in a row.
- **The checkbox** on each row marks a task done without opening it. Done tasks move to **Done** below the open ones, struck through; untick one to bring it back.
- Click a title to open the task: beside the list on the laptop, over it on the phone (**‹ Tasks** comes back).

## A task

- The **title** and the **notes** show as Markdown (links, lists, code), with the short ID and when the task was added, done or last edited. The checkbox beside the title marks it done or reopens it.
- **Edit** (top of the task, beside Delete) turns the title and the notes into fields; **Save** keeps both, **Cancel** leaves them as they were. Typed text survives leaving the page in the same window: the task opens in Edit again with "Draft kept" until you save or cancel. When an agent changed the notes while you were editing, Save says so and lets you keep your text or take theirs.
- **Links**: tap one to open it (a URL in the browser, an `lp:` ID at its object); × removes it. **+** (Add link) shows a field: paste a URL, `owner/repo#12` or an `lp:` ID and press Enter or **Add**; the field hides again after adding or **Cancel**. The same link twice is kept once.
- **Delete** (top of the task) is for a task added by mistake and asks first. **Copy link** is in ⋯.
- **Send to…** (in ⋯) starts a conversation about the task: pick **New agent** (the launch composer), a recent chat or **New chat with** a bot. Launchpad attaches the task to that box as a reference chip and opens it; nothing is sent until you write your message and press Send or Launch.
- The Android app has the same list and task pages (More → Tasks), and opens `lp:task/…` links there. Its ⋯ → **Send to…** puts `lp:task/T-12` in the text of the new agent's prompt or the chat's draft instead of a chip.

## A task as context

Give an agent or a bot a task the way you give it a chat or a folio: as a reference it reads with `launchpad ref read lp:task/T-12` (title, state, notes and links), never its text pasted into the message.

- In the launch composer and an agent's message box, type `#` and pick a task (group **Task**; `#task` narrows to tasks); it becomes a `#task:T-12` token linked to the task, with its chip.
- In every message box (agent, chat, composer), **Add context → Task…** lists the workspace's tasks, open ones first, with search.
- Pasting `lp:task/T-12` or a `/tasks/T-12` link also attaches it; an `lp:task/T-12` typed in the text is read as a reference too (this is what the Android app's **#** button in its message boxes inserts).

## Agents

Agents use `launchpad task`:

- `launchpad task list [--state open|done]`, `launchpad task show T-12`, `launchpad task find --resource <url>` or `launchpad task find <words>` (look up before adding, so a link already tracked is not added twice).
- `launchpad task add "<title>" [--notes "…" | --notes-file <file>] [--link <url>]…`
- `launchpad task edit T-12 [--title "…"] [--append "a line"] [--notes-file <file>]`: `--append` adds a line to the notes and never loses another writer's text; `--notes-file` replaces them and is refused when they changed since the agent read them.
- `launchpad task done T-12`, `launchpad task reopen T-12`, `launchpad task link add|rm T-12 <url>`, `launchpad task delete T-12`.

The commands of the earlier task records (`upsert`, `event`, `set`, `resource`, `verified`, `coverage`, `merge`, `link <T-12>`) still run for a short time: each maps onto the list (a key or an event becomes a line of the notes) or does nothing, with a note on stderr. Update routines and bot instructions to the commands above.

## The earlier task records

Tasks used to carry states, assignees, "done when" lines, a timeline, keys and coverage. When Home starts on this version it keeps those records as a backup and moves each open or done task into the list once, with its ID, title and links. Its description, what it waited for, its parked date, its "done when" lines, its meaningful timeline entries (with their dates and links) and its keys that are not links become its notes. Dropped and merged tasks stay only in the backup. Sessions and topics that were linked to a task stay as they are.

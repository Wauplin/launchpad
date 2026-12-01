# Tasks

A task is an outcome you committed to (finish the credits API, answer a Slack thread once a fix ships, publish a blog post), with the places where it lives and a timeline of what happened. Launchpad keeps the list; you and your bots keep it true. Tasks are shared records of a workspace: you and every agent or bot with propose access to the Launchpad CLI create, edit, assign, close and reopen them. Assignment and following say who keeps a task true; they give no permission.

Open **Tasks** in the laptop sidebar (under Today) or in **More** on the phone. Each task has a link (`/tasks/T-12`) and a short ID (`lp:task/T-12`) that works in **Go to**, in message boxes and as a folio link.

## The list

Tasks are grouped by whose move it is: **Waiting on you**, **Waiting on a bot**, **Not sorted**, then folded groups **Waiting on others**, **Parked** (until a date: the task comes back on that day), **Long-running** (no end to check), **Done** and **Dropped**. Done and dropped tasks stay in the list for 90 days; `launchpad task list --state all` and search find them later. An area word (`billing`, `docs`) is a filter chip. A row shows the newest evidence, how many "done when" lines are ticked, and an amber count when Today items about the task's links wait for your click. The footer says how fresh the list is per source, as the scanning routine stamped it (`partial` in amber).

**New task** takes a line and, optionally, a link (a Slack or GitHub link becomes its origin).

## A task

- **Waiting for your click**: the Today items about its GitHub items, Local PRs and sessions, each with Open. They are still counted once, on Today.
- **Done when**: optional completion notes (`PR merged`, `Thread told`), ticked with a link as evidence. They help you and the bots decide; nothing closes a task on its own.
- **Timeline**: evidence, newest first: what happened, when, the link and who observed it. Edits (title, waiting on, assignee, close, reopen) show who made them. A note adds a line.
- **Links**: typed links with a role: origin (where the commitment was made), work (pull requests, Local PRs, sessions), outcome (a release, a docs page, the closing reply) and reference.
- **Description**, then **Sessions**: the sessions of the task's topic, of the item topics of its GitHub links and those it links. Nobody maintains this list.

**Close** moves a task to Done, **Reopen** brings it back with its history. ⋯ has **Ask** (your question goes to the assignee bot's thread of this task, one per task, with the task as context), **Edit** (title, description, waiting on, assignee, area, parked until, long-running), **Park**, **Drop** and **Copy link**.

## Evidence

Events come from three writers: you, bots during the runs they already do (`launchpad task event`), and Home for what it already knows without any call: a Suggestion posted on an item, a Local PR published or merged, a report card filed about an item, a session linked to an item. Home never polls GitHub or Slack for tasks. An event is written once per kind and link, so a routine that reports the same merge every morning writes it once.

## For bots

Bots write tasks with the Launchpad CLI (propose access); `launchpad task --help` lists every option.

- `launchpad task find --resource <url> | --key <key> | <words>`: look up before writing.
- `launchpad task upsert --key <link or id> [--key-slug <slug>] --title "…" [--origin <url>] [--file <description.md>] [--waiting-on you|others|<bot>] [--assignee you|<bot>] [--done-when "…"]…`: the task that holds the key, else a new one. Home makes a link canonical (`github:owner/repo#12`, `slack:<channel>/<thread ts>`, `url:…`), so the same thread finds the same task whatever reply was linked; `--key-slug` keeps one task per action of a thread. An existing task keeps its fields (its title changes only with `--retitle`), so a daily routine never overwrites your edits. Done and dropped tasks keep their keys. Every write answers what Home did (created, found, updated, unchanged), the fields it kept and other open tasks with the same origin or work link.
- `launchpad task event <T-12> --kind opened|merged|released|documented|replied|issue|discussion|note|decision --link <url> [--text "…"] [--at <date>]`.
- `launchpad task resource add|rm <T-12> <url> [--role origin|work|outcome|reference]`.
- `launchpad task set <T-12> [--state open|done|dropped] [--reason "…"] [--tick <line> --link <url>] [--waiting-on …] [--until YYYY-MM-DD] [--assignee …] [--follow <bot>] …`.
- `launchpad task verified <T-12>… | --all-mine` stamps a recheck without an event; `launchpad task coverage --source <name> [--partial] --note "…"` stamps the list's freshness at the end of a scan.
- `launchpad task link <T-12>` puts the agent's own session in the task's topic; `launchpad task merge <T-14> --into <T-12>` moves a duplicate's keys, links and evidence and leaves it as a redirect.
- `launchpad task list [--state] [--waiting-on] [--assignee] [--repo owner/repo] [--json]` and `launchpad task show <T-12> [--json]` read; `launchpad ref read lp:task/T-12` does too.

Tell a bot when to act on tasks, ask first or report back in chat or in its routine instructions: tasks add no approval gates and no per-bot settings. Keep routine pull request sweeps in their review workflow; a task is for a commitment worth following across Slack, GitHub and releases.

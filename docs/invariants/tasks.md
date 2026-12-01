# Tasks

The design invariants every change in this area must keep. Read this page before changing the area, and update it in the same commit when a rule changes or a new one appears. [AGENTS.md](../../AGENTS.md) keeps only the cross-cutting rules; index of all areas: [README.md](README.md).

- A task is a title, a done checkbox, free-form notes and a flat list of links, in one workspace (`launchpad_automation::tasks`, tables `task`, `task_link`, `task_seq`). Only the title is required. There is no assignee, follower, waiting state, parking, timeline, done-when checklist, key, coverage, linked session or topic, Today item or count, and no Home-written evidence: tasks stay a todo list, and workflow between people and bots lives in instructions and chat.
- The owner and every session with propose access to the Launchpad CLI of the workspace add, edit, complete, reopen and delete any task; reads are open to every level. `/api/tasks/{workspace}…` is the agent boundary (`Names::Workspace`).
- A task's short number (`T-12`) never changes and is never reused, also after a delete (`task_seq`).
- Every write runs in one transaction on Home's single writer. Appending to the notes and adding a link never lose another writer's change; a replacement of the notes that names the text it replaces (`notes_base`) is refused when it changed meanwhile, and the UI shows both versions instead of overwriting.
- Home computes each link's canonical key (`resource_key`) and keeps the text as pasted: a link is stored once per task in any form, and `find --resource` finds the tasks that hold it.
- A task is context only as a reference (`LpRef` kind `task`, `lp:task/T-12`): the `#` picker, Add context → Task…, a paste and Send to… all add the same `refs` entry, and the recipient reads it with `launchpad ref read`. Send to… only opens a composer or message box with the reference attached (a bot chat gets it through `useChatHandoff`); the owner always sends.
- The earlier task records stay in `task_v1*` as the migration backup until they are compared with the list and deleted; `migrate_v1` moves each kept task into the list once (`task_v1_migrated`), so a deleted task never comes back.

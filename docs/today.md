# Today

**Today** is the first page (`/`) on the laptop and the first tab on the phone. It lists every decision that waits for you in the window's workspace, one compact row per decision, so a long list fits on a few screens. Each row has its buttons, so you decide without leaving the page. What waits here reaches GitHub or other people only with your click and its confirmation (agents act directly only on what you explicitly asked them, see [GitHub](github.md#direct-writes-on-your-request)).

## Rows

Rows are grouped by filter, with a heading per group under **All**, then newest first. Each filter is a chip with its count and its own address (for example `/?filter=send`).

The icon at the start of a row says what it is; hover it for its name. GitHub suggestions use GitHub's icons. Each row has one button, its main action, with a short label (**Merge**, **Fix merge**, **Review**, **Resume**, **Answer**, **Start**, **Open**); a finished or failed agent also shows **Archive** next to it. The other actions are in **⋯** at the end of the row. A row with something to read (a question, an agent's last message and branch, a proposal, a message, a suggestion) opens its full card below the line when you click its title. An agent's last message shows its beginning; when it is cut, the arrow after **…** shows the full message, and the arrow at its end folds it back. Rows that need reading first have **Answer** or **Review** as their main button, which opens the card. A finished or failed agent's opened row also has a message box under its last message: type a message to steer the agent without leaving Today (**Reply** in **⋯** opens the row and puts the cursor in the box). Once sent, the row leaves Today while the agent works, and comes back when the agent finishes again. A bot's agent is messaged in its chat instead.

Each agent has one row. When an agent that needs you has a Local PR, the Local PR shows as a line under the agent's row ("Local PR · branch → base"), and the row counts once; click the line to open the Local PR. A Local PR whose agent does not need you (seen, running or gone) has its own row.

On the phone, the page starts with the filter chips (**All** shows the count) and **Start all**. Each row shows its title on up to two lines and only its main button, with a one-word label (**Merge**, **Fix**, **Review**, **Open**, **Start**, **Add**, **Create**, **Send**), and no **⋯**. Tap the row to open it: it shows the card or the agent's last message, then the message box of a finished or failed agent and the other actions as a list (**Open agent**, **Archive**, **Mark seen**, **Mark read**, **Dismiss**).

A **report** is a card a bot or an agent writes about one thing it handled, usually a GitHub pull request or issue: what it did (merged, approved, commented, waiting, closed) or a question for you. Each report is its own row, so a bot that handles ten pull requests in one run gives ten rows, each with the pull request's link, the text and **Open agent**. A new report about the same pull request from the same bot (or agent) replaces the one that still waits.

A link to one row is `/?card=<id>`: it highlights the row and opens its card. Links to a card use it (`/?card=session:<id>`); a bot's session links to the bot's chat instead. When the item no longer waits, the link opens the session (a bot's chat for a bot's session). A finished bot session's **Open** opens its chat; **⋯ → Open in Agents** shows its trace.

| Filter | Rows | Buttons |
| --- | --- | --- |
| **Answer** | An agent asks a question; a report that needs you; a bot that asks or mentions you in a channel or DM (one row per channel, see [Asks in Today](channels.md#asks-in-today)). | **Answer** opens the answer choices in place; **⋯ → Open agent** opens the agent to type another answer. A report: **Reply** opens it, with a field whose text goes to the bot or agent that wrote it (the card then counts as answered); **Mark read** in **⋯**. A channel ask: **Reply** opens the ask and the channel's message box, and your message posts as a reply; **⋯** has **Open channel** and **Mark read**. The row leaves when you post, read the channel or mark it read. |
| **Review** | A finished agent you have not seen; a failed or interrupted agent; a Local PR not yet published; a report of what an agent did; an agent CLI that runners updated on their own. | Report or CLI update: **Mark read** moves it to Done (a CLI update's title opens its runners, old and new versions and release notes); a click on the title opens its text. Finished with a merge that stopped (a conflict or a failure): the row says **Not merged**, its card gives the reason, and **Fix merge** sends the problem back to the agent. Finished with a Local PR: **Review** opens the Local PR. Finished after creating or editing a [folio](folios.md): **Open folio** opens it. Finished without either: **Merge** when it is safe (its tooltip names the branch and the base), otherwise **Review** when there are changes not yet merged or in a pull request (it opens the agent's Changes), otherwise **Open agent** (it opens at the agent's last message). Failed: the row says **Failed:** and why (the harness's error, or why the launch could not start, such as a worktree Home could not prepare), and **Resume**. Both: **Archive** next to the main button (in the list of the opened row on the phone), and **⋯** with **Open agent** (when it is not the main button) and **Mark seen**. Local PR on its own row: **Review** opens its page, to publish or merge it. |
| **Approve** | A proposal card from a bot or an agent; a new major version of an agent CLI other than Claude Code and Codex (see [Agent CLI updates](home-and-runners.md#agent-cli-updates)). | CLI update: **Approve** installs it on the runners that wait for it, **⋯ → Skip this version** removes it. Proposal: **Start** (or Send, Schedule, Create routine, Apply, Create channel, Add to channel) on the row, **Dismiss** in **⋯**; the card's **⋯** adds **Edit**. **Start all**, next to the APPROVE heading (and in the Approve filter), starts every waiting card that starts something after one confirmation: reports, ready cards, status lists and failed or uncertain cards are left out. It then says how many started and why the others failed. A ready card opens with **Review** and has the button of its action (for example **Merge** or **Post**), with **Dismiss** in **⋯**; Start all skips it. |
| **GitHub** | A suggestion (a comment or review written by an agent). | **Review** opens it (**Edit**, **Post**, **Discard**); **⋯** has **Open on GitHub** and **Open agent**. |
| **Fix** | A routine whose last run failed, a failing or broken [oracle](oracles.md#today) (one row per oracle, updated in place, until its next True or False or your **Mark read**; for a broken one, until you save a version that passes), a runner that runs another build, a newer Launchpad for Home's Space (or a Home update whose build failed), and an agent CLI update that did not install. | **Open** opens the routine, the oracle or Home and runners (an oracle's **⋯** has **Test now**, **Pause** and **Mark read**); a Home update card has **Update Home** with **Then update the runners**; a CLI update has **Retry**, or the command to run on the runner when Launchpad cannot write the CLI's folder. |

**Merge** shows only when the merge is safe: the agent is Done and its turn is saved on Home (no **Saving** or **Not on Home** mark), its runner is connected (or its folder was removed and Home merges from Home Git), the branch is on Home with new commits, nothing is uncommitted and the base branch did not move. Merge sends the commit the row showed; Home refuses it when the branch moved since. The row stays until the merge is complete; a merge that waits keeps the row with **Review**, and a merge that stopped keeps it with **Fix merge**.

**Done** lists what you handled in the last 30 days and what happened (for example "Posted on GitHub"), with a link to the agent.

## Clean up

**Clean up…** in the page header (laptop) clears what no longer needs you in the window's workspace. It first lists, without changing anything, what would go and why, and what stays with why:

- Suggestions not yet posted and reports that ask nothing about a GitHub issue or pull request that is now closed or merged. Launchpad reads each item on GitHub when it builds the list, and again just before each change; when GitHub cannot be read, the item stays.
- Suggestions and reports superseded by a newer one of the same bot (or agent, when no bot wrote it) about the same item: the older ones go, the newest stays. A Suggestion is superseded only by one of the same kind that answers the same comment, or when a newer Suggestion of its item (any agent of the workspace, any kind) marked it superseded when it was saved, which also hides it in the Chrome extension.
- Finished automation threads with nothing waiting, by the rules of **Archive automation threads** ([Agents](agents.md)). A thread that only waited for one of the Suggestions or reports above goes with them.

Questions (reports that need you), uncertain or failed Suggestions and replies, items still open, threads you started or wrote in, and anything that asks, works, sleeps or failed stay. **Clean up N** then discards those Suggestions, marks those reports read and archives those threads, only the listed ones that are still eligible: running it twice changes nothing. Agents with admin access run it with `launchpad today cleanup [--workspace <id>]` (a preview; `--apply` removes the listed items, `--apply --ids '[…]'` only some of them); each run lands in the activity list, whose **Undo** brings back its Suggestions, reports and threads unless they changed since.

## Counts

Every attention count comes from this list: the **Today** count in the sidebar and on the phone tab, the workspaces of the sidebar's workspace menu, the phone's workspace sheet, the window title and the app badge. Counts that need you show as amber pills, the others as plain grey numbers. **Agents** shows only how many agents run (grey) or wait for quota (amber).

## Workspaces

A row belongs to the workspace of its folder, its agent or its repository. Rows about a repository without a folder, or an agent outside every workspace, are not listed. A few things belong to no workspace and show in every one: a runner to update, and a tool or preset proposal without a workspace.

## Where the history is

- Proposals: Today → Done, and the bot's chat at the turn that wrote them, as one-line receipts.
- Sent or discarded messages and posted suggestions: Today → Done.
- Agent branches: the **Branches** tab of the folder page.
- Notifications and review requests: github.com.

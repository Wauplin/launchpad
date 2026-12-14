# GitHub

GitHub's own website owns notifications, issues and pull requests; the [Chrome extension](#on-githubcom) adds Launchpad to it. Launchpad keeps what it owns: agents and their branches, Local PRs, Suggestions (agent comments and reviews), private notes, item links and reports. It never caches or polls GitHub items: every link about an issue or pull request opens github.com, and folder pages link to the repository's pull requests and issues there.

Sign in with `gh auth login` on the machine that runs the daemon. Launchpad reads the token with `gh auth token` and calls the GitHub REST and GraphQL APIs directly, only when a feature needs the answer, and stores no response. Settings → GitHub shows Home's GitHub login and the Git identity of agents' commits. When GitHub's rate limit runs low, the status bar warns.

**Rule: nothing reaches GitHub without your click.** Agents can write comments, reviews and pull requests, but they stay local until you publish them. The one exception: a bot [publishes its own Local PRs as draft pull requests](bots.md#publish-draft-pull-requests) when its instructions say so. Once a branch is on GitHub, agents you launch on it push their commits to it (see [Continue a pull request](#continue-a-pull-request)).

## Issues and pull requests as context

- Name an item in a prompt (a link, or `#` in the composer, which searches the folder's repository on GitHub as you type) or add it as context. The agent gets the item's repository, number and link, and reads it with its own tools.
- **Review with agent** (from the extension) gives an agent the PR and review instructions. The agent writes its review as a suggestion.
- Clone from GitHub suggests the repositories you pushed to recently, read from GitHub when the dialog opens; you can also type any `owner/repo`. When GitHub refuses Home's address because the organization has an IP allow list, the dialog offers **Add route and clone**: an [exit route](exit-routes.md) through a runner that GitHub accepts.

## Continue a pull request

Paste a link to a pull request, or to one of its comments, in the composer prompt (or add it as context) and say what to change. When the folder's `origin` or `upstream` is the PR's repository and **From** is a new worktree, **Push to PR #N** is checked by default:

- Home reads the PR on GitHub with its own login (runners need no GitHub credential), fetches its head (`pull/N/head`) into the session's branch, and the runner creates the worktree from it.
- The agent commits; its branch goes to Home at the end of every turn, and Home pushes it to the PR branch (`origin`, or the fork's URL derived from it). Home never force-pushes; if the PR branch moved, the session shows it and the agent rebases on it.
- The worktree is never merged by Launchpad and cannot become a Local PR: the pull request is the review.
- Uncheck **Push to PR** to keep the work on Home in a normal worktree.

Pushing to a fork's branch needs write access to it ("Allow edits by maintainers" or your own fork).

## Suggestions

Agents write comments and reviews with the `launchpad suggest` CLI. They are saved as suggestions, never posted:

```sh
launchpad suggest review --repo owner/repo --number 123 --head <commit> --body-file review.md --event approve --comments-file comments.json
```

`--comments-file` (reviews only) holds the review's line comments, a JSON array of `{"path", "line", "side", "start_line", "body"}` (`side` is `RIGHT` by default or `LEFT` for a removed line; `start_line` is optional, for a range). A comment body may hold a ```` ```suggestion ```` block. On a Local PR, the line comments become notes on those lines.

A suggested review is a Today card (and a line in its bot's chat): **Review** shows its summary and line comments, **Edit** changes the summary and event or removes line comments (the extension's timeline also edits each line comment's text), and **Post review** sends the summary and every line comment to GitHub as one review at the commit the agent reviewed. Post first reads the pull request's head on GitHub: when it moved, nothing is posted, the line comments count as outdated and you ask the agent for a fresh review. **Open on GitHub** opens the pull request. Posting a suggestion claims it, so it cannot be posted twice. Agent text published from a suggestion ends with its [attribution line](agents.md#attribution).

A suggested comment can answer one comment: the agent adds `--reply-to <comment>` (`issuecomment-<id>`, `discussion_r<id>`, the comment's URL, a review thread's `PRRT_…` ID or a bare comment ID). Home reads that comment on GitHub when the suggestion is saved. Its card says **Reply to <author>'s comment**. **Post** sends a reply to a review comment into its thread, and a reply to a conversation comment as a new comment that starts with a quote line linking it.

With the Chrome extension, you can also **Insert** a suggestion into GitHub's own comment box and post it there with GitHub's button. The card then says **Inserted on GitHub** and offers no Post (Discard stays); once you post it, it says **Posted by you on GitHub** and leaves Today. See [On github.com](#on-githubcom).

A suggestion can carry actions on its issue or pull request, which the same Post click runs after the text, once each, in this order:

| Agent flag | What Post also does |
|---|---|
| `--reopen` | Reopens the issue or pull request |
| `--update-branch` | Updates the pull request's branch with its base branch |
| `--ready-for-review`, `--convert-to-draft` | Marks the draft pull request ready for review, or converts it to a draft |
| `--request-reviewers ana,org/team` | Requests reviews from these people and teams |
| `--close`, `--close completed`, `--close not-planned` | Closes the issue (with that reason) or the pull request (without merging) |
| `--duplicate-of 12` | Closes the issue as a duplicate of #12; the comment starts with `Duplicate of #12`, which GitHub links |

The card lists them under **After posting, also** with a tick each: untick one to skip it, and edit the reviewers of a review request. Its button names what the click does, for example **Comment and close** or **Post comment, mark ready for review and request reviews**. An agent can also suggest actions without any text (`launchpad suggest action`, or `launchpad note` with the flags and no `--suggest-file`), such as a close without a comment: the card has no text to edit or insert, and its button is the action itself (**Close as not planned**). Actions run after the comment or review is recorded as posted. A failed action is shown on the card and never retried; the others still run. When every action of an action-only suggestion failed and GitHub refused each one, nothing changed and it stays a draft.

A suggested review can carry a follow-up: an approval with `--merge squash|merge|rebase` merges the pull request at the reviewed head, and `--run-ci` approves the head's GitHub Actions runs that wait for a maintainer. Uncheck the follow-up to post only the review. Follow-ups run after the review is recorded as posted. A failure reports that the review was posted and never retries the follow-up.

Agents can also prepare **Approve and run workflows** for a pull request whose workflow runs wait for a maintainer, as a ready card (`github.run-ci`, see [Bots](bots.md#proposals)). It runs the pull request's code in the repository's CI, so it stays your click, like GitHub's own button.

### Direct writes on your request

When you ask an agent or bot, or its instructions say so, to comment, reply, review, approve, close or merge, push its commits to a pull request or publish its pull request, it does it itself, with no card to click:

- `launchpad suggest comment|review|action … --post` saves the suggestion and posts it at once, signed `posted automatically`, with the same ledger, topic links and actions as your Post click: `--close` and `--duplicate-of` close the item, and an approving review with `--merge squash|merge|rebase` merges the pull request at the reviewed head.
- `launchpad pr push-to --repo owner/repo --number 123 --head <commit>` pushes the agent's own `lp/` branch to the pull request's branch, like your **Push to this PR**: a fast-forward only, never forced, to the repository or a fork whose author lets maintainers edit. Home then pushes the branch's next commits there too.
- `launchpad pr publish --head <commit> [--ready]` publishes the agent's own Local PR, ready for review with `--ready`.
- `launchpad suggest discard <id>…` and `launchpad note delete <id>…` remove the agent's own Suggestions and private notes from Launchpad, for example when you ask it to clear its earlier ones from an item's timeline (`launchpad suggest list` and `launchpad notes` give their IDs; the first 8 characters are enough). Only those its bot (or, without a bot, its session) wrote in its workspace: never your notes or another bot's or agent's items. A posted Suggestion stays on GitHub: only Launchpad's record goes. One being posted, uncertain or inserted into GitHub's box stays for you.

Launchpad does not check who asked: the agent's instructions and your requests decide when it acts directly and when it prepares a suggestion or Local PR for your click. Home checks only what the agent can do: propose or admin access for `--post`, a repository of the session's workspace, the agent's own `lp/` branch for a push (a fast-forward at the commit it checked), its own Suggestions, notes and Local PRs. A merge passes the reviewed head to GitHub, which merges only at that commit and applies its own permissions and branch protection. CI runs go through `launchpad ci approve` (below), not `--run-ci --post`; force pushes, pushes to a default branch and other deletions have no agent command at all. Each direct post, push and removal is a line in the activity list (`launchpad activity list`), a removal with the record as it was. An agent with the GitHub CLI tool can also call `gh` and `git push` itself (the proxy signs and logs those writes); its instructions point it at the checked commands above.

### CI approval by agents

An agent with propose or admin Launchpad CLI access (the default for agents and bots; read-only sessions cannot) may approve those waiting runs itself, without your click: `launchpad ci approve --repo owner/repo --number 123 --head <commit>`. Its instructions say to do it only after reading the whole diff, never for a pull request that changes CI configuration or looks like spam or malicious. Home enforces the critical part itself, with your GitHub login, and refuses:

- a head that moved past the commit the agent named (the files Home checks are those of that head);
- a pull request whose changed files include `.github/workflows/`, `.github/actions/`, any `action.yml` or `action.yaml`, or another CI service's configuration (`.gitlab-ci.yml`, `.circleci/`, `azure-pipelines.yml`, `Jenkinsfile`…), or that changes too many files to check;
- a repository held only by folders of another workspace.

Only runs of that head that wait for a maintainer are approved. Each approval adds a private note to the item's timeline ("Approved 2 GitHub Actions runs…"), so you see it on GitHub with the extension, and a line in the activity list of the session's bot chat.

## Local PRs

A Local PR is a pull request that exists only in Launchpad: a branch on Home Git, a title, a description and review notes. Review and publish it from any device, also while the machine that ran the agent sleeps. Publish it to GitHub when it is worth it, or merge it on Home.

![A Local PR with a note for the agent](images/localpr.webp)

```mermaid
flowchart LR
    A["Launch with<br/>When done: Local PR"] --> B[Agent commits on lp/branch]
    C["launchpad pr create<br/>(from an agent)"] --> B
    B --> D[Review: Description, Changes, Commits]
    D -->|Notes| E[Agent updates the branch]
    E --> D
    D --> F[Publish to GitHub]
    D --> G[Merge on Home]
    D --> H[Discard]
```

- **Create**: choose **When done → Local PR** in the composer's options, or let an agent run `launchpad pr create` in its worktree. **When done → Draft PR** or **Open PR** also publishes it on GitHub once the agent's turn is saved (your own launches only; see [Worktrees and merging](agents.md#worktrees-and-merging)). Local PRs opened by one agent form a **change set**: their pages link to each other, and **Publish all** publishes them together and links the pull requests to each other. Publish all first checks that every branch is still at the commit you reviewed, and publishes nothing when one moved.
- **Review**: line notes store their path, line and side separately from editable text. Notes save on Home without a Save notes button. **Publish…** opens branch, draft and fork options; the bar also has **Merge** and **⋯ → Discard**. The agent keeps the title and description up to date with `launchpad pr update`. **Notes** (general or per file) go back to the agent as one message. While notes wait, **Send notes to agent** is the primary button; otherwise **Publish** is.
- **Publish**: choose a remote branch name and GitHub draft or ready, then confirm. Home pushes exactly the commit you reviewed (a newer push asks you to review again) and creates the PR, its description ending with the agent's [attribution line](agents.md#attribution). Check **From my fork** when you cannot push to `origin`: Home pushes to your existing GitHub fork and opens the PR from it. After publication, the Local PR stays open to agents: new commits on its branch reach the published branch through Home, never forced, and a later `work finish` on the branch continues this Local PR instead of opening a second one (until its pull request is closed or merged on GitHub). Its title and description change only together with the pull request's: an agent runs `launchpad pr update --github` (a bot for its own Local PRs; action `local-pr.update-published` for you). `launchpad pr show` reports in `sync` whether GitHub has the branch's newest commit. Its page then shows **PR #N** instead of Publish and Merge: review and merge it on github.com (**Open on GitHub**); the Local PR follows the merge (below). Until GitHub has the newest commit, the Local PR and the agent's branch show **Not on GitHub yet**, with the last push error; **Refresh** retries. If the push fails and the remote shows that nothing arrived, the Local PR unlocks itself. Otherwise a banner offers **Unlock**, and a branch that was already pushed keeps its name for the next Publish.
- **Merged on GitHub**: Home checks a published Local PR's pull request on GitHub when you open or refresh its page (at most every two minutes, **Refresh** always) and every 30 minutes. Once GitHub merged it (merge, squash or rebase), the Local PR reads as **Merged**, keeps its **PR #N** link and Home stops pushing the branch there. If the branch has newer commits on Home than the merged pull request, it stays published with a note: open a new Local PR for them. A failed read changes nothing and the page says why.
- **Link existing pull request** (in **⋯** of an open Local PR): when the branch was published outside Launchpad (for example with `gh pr create`), give the pull request's number or URL. Home reads it on GitHub and links it only when it is in the folder's repository, targets the Local PR's base branch and its head is exactly the commit shown on the page, the branch's tip on Home. It pushes nothing, opens nothing and never pushes to that pull request later. Linking the same pull request again changes nothing; a Local PR already published elsewhere, or with an unfinished publication, is refused. A merged pull request marks the Local PR merged at once. Agents prepare this click with a ready card (`launchpad propose ready` with action `local-pr.link-pr`, args `[<Local PR ID>]`, input `{"pr": "<number or URL>", "head": "<commit>"}`).
- **Merge**: Home pushes the reviewed commit to the base branch on the folder's remote, then fast-forwards the base branch on Home. When the remote refuses the push (a protected branch, for example), nothing is merged and the Local PR shows why; publish it instead. It never forces or retries automatically. If the base branch moved, send a note asking the agent to rebase.
- **Discard** deletes the branch on Home. Its tip stays restorable for 30 days (folder page → Launchpad branches). An agent with admin access (Ask Launchpad) can discard a Local PR when you ask it (`launchpad local-pr discard <id>`), and an agent with propose access can prepare it as a ready card; the chat's Undo reopens it at the branch tip it had.

Publication and merges wait until the Local PR's agent is idle.

## Team notes on Home

A workspace can have a team bucket: a private Hugging Face bucket that receives every new note about a GitHub item of the workspace, visible to every member of the bucket ([Team notes](team-notes.md) explains the setup, the privacy model and the format). Connect it in **Settings → GitHub → Team notes** (bucket `namespace/name` and the repositories whose items take notes), or from the Chrome extension. Home checks with its own Hugging Face login (`hf auth login` on Home) that it can read and write the bucket, refuses a public bucket, and records its Hugging Face account and GitHub login: they sign the records Home writes.

With a team bucket:

- `launchpad note` (agents), Home's own notes (after `launchpad ci approve`) and your notes from the extension (`note.write`) become records of the team bucket, written by Home with its own Hugging Face login: they reach the team whether or not a browser is open. An agent's record names its bot (`Reviewer (Launchpad)`, or `Launchpad agent (Launchpad)` without a bot); never a session title, a chat or a Home address. `--head <sha>` keeps the pull request commit the agent inspected.
- A note about a repository that is not in the bucket's repositories is refused, and so is a note whose upload fails (the bucket is missing, Home lost access, the Hub does not answer): the command fails with "not sent". Home never keeps such a note somewhere else and never writes to another bucket.
- `--reply-to-note` names a record of the item in the bucket. `launchpad notes` lists the item's older Home notes and its team records (an unreadable bucket is an error).
- Agent suggestions about the bucket's repositories are shared too: a note's `--suggest-file` and action flags, and `launchpad suggest comment|review|action`, upload a `suggest` record (the public text, line comments, the one action, the head and the id of its note; never the session, the prompt or Home's address) whose id is the Home Suggestion's id. The Home Suggestion is saved only once the upload succeeded; a failed upload, a repository outside the list or a suggestion the protocol cannot hold (two actions, a review with `--run-ci`) fails the command and leaves nothing on Home.
- **Post** stays one click. After it, Home uploads a `result` record for each step done (the comment or review permalink, the action), signed with Home's Hugging Face account and GitHub login. A result that cannot be uploaded shows **Result not synced** on the Suggestion with **Sync result**, which sends the same record again. Posting by hand (Insert, then GitHub's button) writes no result: the person records it from the team entry in the extension.
- A setup whose check fails stays **Setup not finished** in Settings → GitHub → Team notes: the workspace's notes and suggestions are refused with the reason until it is fixed, never kept on Home instead. Only **Disconnect** returns the workspace to Home notes.
- Your note still goes to the agents that wrote about the item, as before.
- Older Home notes stay on Home, untouched, and are never exported to the bucket. **Disconnect** returns new notes to Home; the bucket keeps its records.

Without a team bucket, notes are Home notes as described below.

## On github.com

The [Chrome extension](../extension/README.md) shows Launchpad inside github.com: a badge on each repository, Local PRs and row states on the Pull requests and Issues lists, row states, unread notes and Review with agent or Ask on the notifications page, a box in the sidebar of each issue and pull request, private notes inside the item's timeline, Ask on comments, live agent cards, suggestions to **Insert** into GitHub's own fields, the line comments of a suggested review under their lines in Files changed. It reads all of this from Launchpad's own records (`/api/ext/*`), never from GitHub.

- **Insert, never submit.** The extension never clicks or submits GitHub's forms. **Insert** fills GitHub's field and adds the attribution line at the end, visible and removable; you post with GitHub's button. Prefill (off by default) does the same without a click when the comment box is empty.
- **Private notes**: each issue and pull request has a private timeline in Launchpad. Agents add a note when something changed (`launchpad note`), optionally with a suggested comment, and you add yours with **Private note to your agents** above GitHub's comment box (**Ctrl+Enter** adds it too). Your note goes to every agent that wrote about the item in the workspace (else to its default bot), and they answer with a note when useful. The extension draws each note, and each suggested comment without a note, inside GitHub's timeline at the moment it was written. A suggested comment shows as its own highlighted section at the bottom of the note, rendered like a GitHub comment, with **Post this comment** (one click: Launchpad posts it as you, with the attribution line), **Comment and close** (the same, then Launchpad closes the issue or pull request without merging), **Edit**, **Insert into comment box** and **Discard**. Only the newest suggestion of an item shows: saving a newer one, by any agent of the workspace, marks the older waiting ones superseded, and the extension hides them (a note whose suggestion was superseded says so). They stay in Today until you discard them or **Clean up…** removes them; one being posted or uncertain stays visible. Notes are never posted. An agent's note stays unread until you open the item's page (visible in a focused window for 1.5 s) or mark it read in the panel; until then, lists and the notifications page show a teal **N new notes** tag on the item, and the panel's **Today** tab lists it under **Unread notes**. A note can link to another note (⋯ → **Copy link** gives a note's link; agents get it from `launchpad notes`): the link shows the note's author and scrolls to it, or opens the other item at that note, and each note lists the notes that reference it. Links to issues, pull requests, comments, commits and people show short, like in GitHub's comments.
- **Bot on GitHub**: a folder setting (folder page → **Bot on GitHub**) that names the bot the extension asks on the repository's pages. **Automatic** uses the last bot you used on the repository, else the workspace's Ask bot.
- **Ask about these lines**: on Files changed, a bot gets a reference to the lines you selected (repository, pull request, path, side, range and head). Home reads the lines from the pull request's diff on GitHub when it sends the message, and gives them to the agent marked as text from the pull request's author. A bot or agent may name only a repository of its own workspace.
- **Push to this PR**: when an agent's Launchpad branch of the pull request has commits since the agent started and Home does not push it to GitHub yet, the extension offers to push it to the pull request's branch. After your confirmation, Home checks that the branch still points at the commit you saw, reads the pull request on GitHub, pushes the branch only as a fast-forward of its head (never forced) and then follows the branch, so the agent's next commits go to the pull request too, as with [Continue a pull request](#continue-a-pull-request). Home pushes only to the pull request's own repository, your own fork, or a fork whose author lets maintainers edit. Agents can prepare the same click as a ready card (`branch.push-to-pr`): the extension then shows **Ready to push** with **Push to this PR** under the agent's newest private note on the pull request (and in the sidebar box and the panel), using the card's branch and commit, never the note's text. The same confirmation applies, and after the push the card counts as done in Today. A card whose branch moved since, is gone from Home, or already goes to the pull request says so instead of offering the button.

### Feedback ledger

Home keeps a ledger of what happened to each suggestion, part by part (a review's summary and each line comment): shown, inserted, posted by hand, confirmed or unconfirmed, posted by Launchpad, dismissed, discarded or outdated, with the final text, the size of your edits and whether you kept the attribution line. A “posted by hand” record is only a claim: Home confirms it when it reads the item's comments on GitHub and finds one by you, written after the insert, with at least 85% of the text (it reads them 20 s, 2 min, 10 min and just after an hour after the claim), else marks it unconfirmed after an hour. Nothing reads the ledger yet; it is kept for a later feedback view. No marker is added to what you post.

### Roadmap

- Attachments (images and files) on private notes.
- An `Idempotency-Key` on `note.write`, so a retried click never stores the note twice.
- Timeline ages that update while the page stays open.

## What waits for you

[Today](today.md) lists what waits for your decision in the current workspace:

- **GitHub**: unposted suggestions. Review requests stay on github.com.
- **Review**: finished agents with their branch (**Merge** when it is safe) or their Local PR (**Local PR** opens it), and Local PRs not yet published whose agent does not need you.

The **Branches** tab of a folder page lists the agent branches with work to look at: commits ahead of their base, uncommitted files or a merge request. Each row has **Changes**, which opens the agent's Changes, and **⋯ → Open agent**.

Sessions linked to a GitHub item automatically join a workspace topic named `repository#number` (for example, `huggingface_hub#5352`). Agents can link their own session with `launchpad link --repo owner/repo --number 5352 --session-id <id>` and optionally `--comment-url <url>`. Creating a suggested comment or review also links its session. Repository references without an item number do not create topics. Agents cannot rename or delete topics or link other sessions.

A Local PR body can name issues in its folder’s repository with `Fixes #5352`, `Closes #5352`, or `Resolves #5352`. These references link its session to each issue and show the Local PR beside the session trace and suggestions in the Chrome extension’s box on that issue. Set or edit the body with `launchpad pr create|update --body-file <file>`. Removing a closing reference removes the Local PR from that issue’s box; the session’s historical link remains.

Suggested reviews also appear in the GitHub timeline with their event and line comments. A line comment's ```` ```suggestion ```` block shows as a red and green diff like GitHub's suggested change (the commented lines at the review's head, read from github.com with your session, then the suggested lines, changed words marked), in the timeline and in the ghost comments of Files changed; it stays a plain code block when the file cannot be read. **Post review and merge** posts an approving review and merges using its suggested method at the reviewed commit; **Post review and run CI** approves waiting workflow runs. **Post review** only posts the review. These actions ask for confirmation and use Home’s publication safeguards. A suggestion's actions show under it with a tick each; the button names the text and the ticked actions (**Comment and close**, **Comment and close without merging** on a pull request, **Request changes and convert to draft**, **Close as not planned** for an action-only suggestion). Untick an action to skip it; tick **close** under a comment to close the item after it. **Edit** works on comments and reviews before you post: a comment's text, or a review's summary and each line comment, as raw Markdown (`suggestion` blocks stay as written). **Leave out** drops one line comment from the review and **Keep it** brings it back. Line comments keep their place in the diff, and the review keeps its event, its merge or CI follow-up and the actions you ticked. **Save** stores the edit in Launchpad only, and **Post** sends the saved text; **Cancel** drops your changes. When Save fails, the error shows and your text stays. Insert remains available for comments. Inserted suggestions must be posted with GitHub’s own button.

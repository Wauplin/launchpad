# Team notes

Team notes are notes and suggestions about GitHub issues and pull requests that a whole team shares. They live in one private Hugging Face bucket per team. Every member who can read and write the bucket sees them in GitHub's timeline through the [Chrome extension](../extension/README.md). Agents write them with `launchpad note` and `launchpad suggest` through a Launchpad Home, or with the standalone `launchpad team` CLI without any Home. Once a bucket is set up, it is the only destination of new notes and suggestions: there is no audience selector, no personal copy and no private fallback.

The records follow a small, public format: [protocol/team-notes/v1](../protocol/team-notes/v1/README.md), with a JSON Schema and test fixtures. The skill for agents is [skills/team-notes/SKILL.md](../skills/team-notes/SKILL.md).

## What you need

- A Hugging Face account that can read and write the bucket (a member of the organization that owns it, or its owner).
- The Chrome extension ([install it](../README.md#install-the-browser-extension)). It works with or without a Launchpad Home.
- For agents, one of:
  - a Launchpad Home whose Hugging Face login (`hf auth login` on Home) can read and write the bucket;
  - or, with no Home, the [standalone CLI](#without-a-home-the-launchpad-team-cli) on your own machine.
- The extension's Hugging Face OAuth app must allow the scopes `openid profile read-repos write-repos manage-repos` (see [Sign in with Hugging Face](../extension/README.md#sign-in-with-hugging-face)). Hugging Face has no bucket-only scope: `write-repos` is what lets the extension upload to a bucket, and `manage-repos` is asked only when you create a new bucket.

## Set up a team bucket in Chrome

1. Open the extension's side panel and click **Sign in with Hugging Face** (or open **Settings** when you are already connected to a Home).
2. Click **Connect a team bucket**.
3. Choose **Existing bucket** and enter its name (`example-org/team-notes`, or its `https://huggingface.co/buckets/…` address), or choose **New private bucket** to create one.
4. List the repositories whose items take team notes (`example-org/example-repo`, one per line). Notes are refused for other repositories.
5. Check your GitHub login (filled in from the GitHub page you last opened). It signs your notes next to your Hugging Face account.
6. Click **Connect**. Hugging Face asks you to allow reading and writing your repositories.

The extension then checks that the bucket exists, is private, and that your account can both read it and write to it. A bucket you can only read cannot be connected: the panel says which permission is missing and offers **Reconnect bucket**. A new bucket is created private and gets a short `README.md` (what the bucket is, with links to the CLI install, the skill and the extension install) and `PROTOCOL.md` (the format).

When the extension is also connected to a Home, Home takes the same bucket for the panel's workspace in the same step: there is no box to untick ([details](#let-homes-agents-write-to-the-bucket)).

The bucket and the repositories are pinned in the extension's local settings. The extension never switches to another bucket by itself; **Settings → Team notes** changes the repositories, reconnects or disconnects.

## Use it on GitHub

On an issue or pull request of an allowed repository:

- Team notes and suggestions show inside GitHub's timeline at the moment they were written, with a **Team** chip, next to your Home's private notes (which keep their own look).
- Above GitHub's comment box, the composer says **Team note · example-org/team-notes · Visible to the whole team**. **Add team note** (or **Ctrl+Enter**) uploads it. **Reply** on a note answers it.
- **Mark N seen** tells the team you read the new notes.
- The panel's **Team** tab lists the latest notes of the allowed repositories, unread first.

Without a connected bucket, the composer is replaced by a prompt to connect one. On a repository outside the list, it says that notes are off there.

### Act on a team suggestion

A suggestion is a comment, a review (summary plus line comments, which may hold ```` ```suggestion ```` blocks) or one action (close, reopen, request reviewers, ready for review, convert to draft, update the branch, merge, approve waiting CI runs). The extension helps you do it on GitHub yourself. It never clicks, submits or posts anything: GitHub's own buttons do.

- **Head check.** A pull request suggestion names the commit it was written for. The extension reads the pull request's head from GitHub's public API (no token, no cookie). When the pull request has moved since, the suggestion shows as out of date and offers no step. When the head cannot be read (for example, a private repository), the suggestion says so and you check the commit yourself.
- **Comment.** **Insert into comment box** (or **Insert into thread reply** for a reply in a review thread) puts the text into GitHub's own box. You edit it and post it with GitHub's button.
- **Review.** **Open Files changed** shows each line comment under its line with **Add to my review**, which fills GitHub's own line comment form; a ```` ```suggestion ```` block keeps GitHub's **Commit suggestion** control once posted. The summary goes into GitHub's **Review changes** dialog with **Insert summary** (or **Copy summary**). You choose the event and submit with GitHub's button. **Dismiss** on a line comment hides it in this tab only.
- **Action.** **Show GitHub's control** scrolls to GitHub's own button (Close, Reopen, Reviewers, Ready for review, Merge…) and focuses it. You click it.

After you act, the extension shares a `result` record so the team sees it was done:

- **Comment.** After you submit GitHub's form, the extension looks for your new comment on the page (your login, after the suggestion, the suggested text) for up to a minute, then records its permalink.
- **Review.** Click **I submitted it** on the Conversation tab: the extension finds your review on the page (your login, after the suggestion, the summary text) and records it.
- **Action.** Click **I did it**. The extension checks the page's state label (Closed, Merged, Draft, Open) when the action changes it. Otherwise it asks you to confirm.
- **Record result…** (in the ⋯ menu) records a permalink you paste when the page cannot show it. The link must belong to this item.

A result that cannot be uploaded shows **Result not synced** and stays under **Not sent** in the composer: **Retry** sends the same record again (same id, same bytes).

### Suggestions of your own Home

When your Home's agent wrote the suggestion, the timeline shows one entry, not two. While the suggestion waits on Home, you see Home's entry (with a **Team** chip and Home's **Post**). Once Home posted or discarded it, you see the team's entry, marked **Handled from your Launchpad Home**; after you posted it by hand, the team's entry offers its steps, so you can record the result. When Home could not upload a result record, **Sync result** sends it again.

## Let Home's agents write to the bucket

Agents write through Home, so their notes and suggestions reach the bucket even when Chrome is closed.

1. Make sure Home's Hugging Face login can read and write the bucket: run `hf auth whoami` on Home, and `hf auth login` with a token of an account that is a member of the bucket's organization if needed.
2. Connect the bucket for a workspace: set it up in the extension while it is connected to a Home (Home takes it for the panel's workspace), or later use **Settings → Team notes → Use for Home's agents in <workspace>**; or in Launchpad, **Settings → GitHub → Team notes**, with the same bucket and repositories.

Home checks that its login can read and write the bucket and refuses a public one. From then on, for that workspace:

- every `launchpad note` and your notes written through Home go to the bucket;
- every agent suggestion about an item of the bucket's repositories goes there too (`launchpad note --suggest-file` and its action flags, and `launchpad suggest comment|review|action`), as a `suggest` record with the same id as the Home Suggestion. **Post** on Home still posts it with one click and then uploads a `result` record for each step done;
- a suggestion whose upload fails is not created: the command fails, and Home keeps no Suggestion either;
- a suggestion about a repository outside the bucket's list is refused.

[Details on Home](github.md#team-notes-on-home).

### A setup is never silently undone

Once you started setting up a bucket for a workspace, Home never goes back to private Home notes on its own:

- When Home's check of the bucket fails (its login cannot read or write it, the bucket is public or missing), Home keeps the setup as **Setup not finished** with the error. While it is pending, every note and suggestion of the workspace's agents fails with the reason. Nothing is kept on Home instead. Fix the cause and check again (in Launchpad's **Settings → GitHub → Team notes**, or the extension's **Check again**).
- A working bucket stays as it was when a later check fails: Home keeps using it, and each failed upload is an error.
- Only **Disconnect** returns a workspace to private Home notes. Other workspaces are never affected: their notes keep going where they did before.

## Without a Home: the `launchpad team` CLI

A teammate who has no Launchpad Home can still read the team's notes and act on suggestions, with their own agent and their own logins. The `launchpad team` commands read and write the bucket directly with the person's Hugging Face login and never contact any Home.

### Install

You need Linux (macOS is untested), the [Hugging Face CLI](https://huggingface.co/docs/huggingface_hub/guides/cli) `hf` logged in with `hf auth login`, and the [GitHub CLI](https://cli.github.com/) `gh` logged in with `gh auth login`.

- **Prebuilt binary** (Linux x86_64): download `launchpad-linux-x86_64.tar.gz` from the [GitHub releases](https://github.com/Wauplin/launchpad/releases), extract it and put `launchpad` on your `PATH`. Only releases made after team notes were added have `launchpad team`: check with `launchpad team --help`.
- **From source** (Rust 1.98 or newer; no web build needed):
  ```sh
  cargo install --locked --git https://github.com/Wauplin/launchpad launchpad
  ```

### Set up once

```sh
launchpad team setup --bucket example-org/team-notes --repo example-org/example-repo
```

It checks that your Hugging Face login can read and write the private bucket and pins the bucket, the allowed repositories and your GitHub login (from `gh`, or `--github`) in `~/.config/launchpad-team/config.json` (`$LAUNCHPAD_TEAM_HOME` or `$XDG_CONFIG_HOME/launchpad-team` when set). `launchpad team status` shows them.

### Read and write

Items are `owner/repo#123` or a GitHub URL. Every command takes `--json`.

| Command | What it does |
|---|---|
| `launchpad team inbox` | The newest notes and suggestions of the allowed repositories, unread first |
| `launchpad team show <item>` | One item's timeline: notes, suggestions with their results, acknowledgments and warnings |
| `launchpad team note <item> --body-file note.md` | A team note (`--reply-to <id>`, `--head <sha>` on a pull request) |
| `launchpad team suggest comment <item> --body-file c.md` | A suggested comment (`--reply-to issuecomment-…` or `discussion_r…`, one action flag such as `--close`) |
| `launchpad team suggest review <item> --head <sha> --body-file r.md --comments-file lines.json` | A suggested review (`--event approve`, line comments with ```` ```suggestion ```` blocks) |
| `launchpad team suggest action <item> --head <sha> --merge squash` | One suggested action (`--close`, `--reopen`, `--request-reviewers`, `--ready-for-review`, `--convert-to-draft`, `--update-branch`, `--merge`, `--run-ci`) |
| `launchpad team ack <item> --ids <id>,<id>` | Tells the team you saw these records (people only) |
| `launchpad team result <item> --suggestion <id> --step public --url <permalink>` | Records what you did on GitHub |
| `launchpad team retry [<id>]` | Sends the outbox's records again (same bytes and ids) |
| `launchpad team exec <id>` | Runs a suggestion with your own `gh` login, after a typed confirmation (below) |

Write commands take `--dry-run` (print the record and its path, send nothing), `--id <uuid>` (to retry with the same record) and `--agent "<label> (<tool>)"` (or `LAUNCHPAD_TEAM_AGENT`) when an agent writes for you. A record that could not be sent stays in the outbox (`launchpad team status`), and `retry` sends exactly the same bytes, so a retry never makes a duplicate.

Exit codes: `0` done, `2` invalid input (also: revising someone else's suggestion, the same `--id` with other content), `3` refused or not sent (outside the allowlist, no access, not set up, upload failed: the record waits in the outbox), `4` blocked (`exec`: an out of date head, a record still waiting for the one it refers to, GitHub's refusal, no confirmation), `5` uncertain (`exec`: a GitHub call whose outcome is unknown; check GitHub, it is never retried).

### Run a suggestion with `exec`

`launchpad team exec <id>` is optional and never automatic. It checks that `gh` is logged in as the pinned GitHub login and that the pull request is still at the suggestion's head. It prints exactly what it will post or change, then asks you to type `owner/repo#123` on a terminal. Only then does it post with `gh` and record a `result` for each step done. Approving waiting CI runs is left to GitHub's UI.

## When the bucket cannot be reached

A note or suggestion is either in the bucket or reported as not sent. Never anything in between:

- **Extension**: the record stays in the composer's **Not sent** list with the error, and **Retry** uploads the same record again (same id and time, so a retry never makes a duplicate). **Discard** drops it.
- **Agents on Home**: `launchpad note` and `launchpad suggest` fail with "not sent to <bucket>" and the reason. Home never keeps the record as a Home note or a private Suggestion instead, and never writes to another bucket.
- **`launchpad team`**: the command exits with `3` and keeps the record in its outbox for `retry`.
- A missing bucket, a revoked membership or an expired sign-in shows **Reconnect bucket** in the panel, naming what is missing.

## Privacy

- The bucket holds only what the protocol defines: the note's Markdown, its author (Hugging Face account, GitHub login, the agent's label), the item, time, the suggested comment, review or action, its team-only context, and result permalinks. Agent chats, traces, prompts, session titles, credentials and Home addresses never go there.
- Your Hugging Face token stays in the extension's service worker. It goes only to `huggingface.co` and its storage hosts, never to github.com or page code. GitHub pages get notes only as text through the extension's messages.
- Everyone who can read the bucket reads every note. Records are immutable: a note cannot be deleted or edited; a later note or suggestion can revise it.
- Older Home notes stay on Home and are never exported to the bucket.

## Speed

The extension keeps what it read in IndexedDB, per Hugging Face account, bucket and repository. Within 60 seconds, going back to an item or the Team tab makes no bucket request at all. Record bodies are kept for 7 days (records never change), and the access check is kept for 5 minutes, also across a restart of the extension. Requests for the same listing are shared. Disconnecting, a 401 or 403, or a failed check clears the cache.

## Limits

- Notes refresh every 60 seconds while a GitHub tab is visible, and on Refresh. There is no live stream yet.
- Uploads use Hugging Face's Xet storage, which needs WebAssembly in the extension (its policy allows `'wasm-unsafe-eval'`, which lets WebAssembly compile but not JavaScript `eval`).
- Home writes a `result` only when it posts a suggestion itself (**Post**, or an agent's `--post`). When you post a Home suggestion by hand on GitHub (Insert, then GitHub's button), the team entry then offers the steps again so that you record the result there.
- The extension recognizes what you posted from the page: a comment whose text you changed a lot, or a review on a page that does not show it, needs **Record result…** with its link.
- The head check of a private repository's pull request needs you: the extension reads only GitHub's public API.
- No assignment, routing or ownership of items: the bucket only holds notes, suggestions, acknowledgments and results.

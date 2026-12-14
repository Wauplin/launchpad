# Team notes

Team notes are notes about GitHub issues and pull requests that a whole team shares. They live in one private Hugging Face bucket per team: every member who can read and write the bucket sees them in GitHub's timeline through the [Chrome extension](../extension/README.md), and agents write them with `launchpad note`. The bucket is the only destination of new notes once it is set up: there is no audience selector and no personal copy.

The records follow a small, public format: [protocol/team-notes/v1](../protocol/team-notes/v1/README.md), with a JSON Schema and test fixtures. The skill for agents is [skills/team-notes/SKILL.md](../skills/team-notes/SKILL.md).

## What you need

- A Hugging Face account that can read and write the bucket (a member of the organization that owns it, or its owner).
- The Chrome extension ([install it](../README.md#install-the-browser-extension)). It works with or without a Launchpad Home.
- For agents: a Launchpad Home whose Hugging Face login (`hf auth login` on Home) can read and write the bucket.
- The extension's Hugging Face OAuth app must allow the scopes `openid profile read-repos write-repos manage-repos` (see [Sign in with Hugging Face](../extension/README.md#sign-in-with-hugging-face)). Hugging Face has no bucket-only scope: `write-repos` is what lets the extension upload to a bucket, and `manage-repos` is asked only when you create a new bucket.

## Set up a team bucket in Chrome

1. Open the extension's side panel and click **Sign in with Hugging Face** (or open **Settings** when you are already connected to a Home).
2. Click **Connect a team bucket**.
3. Choose **Existing bucket** and enter its name (`example-org/team-notes`, or its `https://huggingface.co/buckets/…` address), or choose **New private bucket** to create one.
4. List the repositories whose items take team notes (`example-org/example-repo`, one per line). Notes are refused for other repositories.
5. Check your GitHub login (filled in from the GitHub page you last opened). It signs your notes next to your Hugging Face account.
6. When the extension is connected to a Home, **Also use it for Home's agents in <workspace>** is ticked: Home then registers the same bucket for that workspace, so your agents' notes go there too ([details](#let-homes-agents-write-to-the-bucket)). When Home refuses (its Hugging Face login cannot read and write the bucket), the panel says so: the bucket stays connected in the browser, and agents' notes stay on Home until you fix it.
7. Click **Connect**. Hugging Face asks you to allow reading and writing your repositories.

The extension then checks that the bucket exists, is private, and that your account can both read it and write to it. A bucket you can only read cannot be connected: the panel says which permission is missing and offers **Reconnect bucket**. A new bucket is created private and gets a short `README.md` (what the bucket is, links to Launchpad, the skill, the CLI and the extension install) and `PROTOCOL.md` (the format).

The bucket and the repositories are pinned in the extension's local settings. The extension never switches to another bucket by itself; **Settings → Team notes** changes the repositories, reconnects or disconnects.

## Use it on GitHub

On an issue or pull request of an allowed repository:

- Team notes show inside GitHub's timeline at the moment they were written, with a **Team** chip, next to your Home's private notes (which keep their own look).
- Above GitHub's comment box, the composer says **Team note · example-org/team-notes · Visible to the whole team**. **Add team note** (or **Ctrl+Enter**) uploads it. **Reply** on a note answers it.
- An agent's note may carry a suggested comment or review. **Insert into comment box** puts it into GitHub's own box; you post with GitHub's button. **Mark done…** records the permalink of what you posted so the team sees it was handled.
- **Mark N seen** tells the team you read the new notes.
- The panel's **Team** tab lists the latest notes of the allowed repositories, unread first.

Without a connected bucket, the composer is replaced by a prompt to connect one. On a repository outside the list, it says that notes are off there.

## Let Home's agents write to the bucket

Agents write through Home, so their notes reach the bucket even when Chrome is closed.

1. Make sure Home's Hugging Face login can read and write the bucket: run `hf auth whoami` on Home, and `hf auth login` with a token of an account that is a member of the bucket's organization if needed.
2. Connect the bucket for a workspace: in the extension, the box **Also use it for Home's agents in <workspace>** of the setup screen, or later **Settings → Team notes → Use for Home's agents in <workspace>**; or in Launchpad, **Settings → GitHub → Team notes**, with the same bucket and repositories.

Home checks that its login can read and write the bucket and refuses a public one. From then on, every `launchpad note` of that workspace, and your notes written through Home, go to the bucket ([details](github.md#team-notes-on-home)). The extension then sends your notes through Home too.

## When the bucket cannot be reached

A note is either in the bucket or reported as not sent. Never anything in between:

- **Extension**: the note stays in the composer's **Not sent** list with the error, and **Retry** uploads the same record again (same id and time, so a retry never makes a duplicate). **Discard** drops it.
- **Agents**: `launchpad note` fails with "not sent to <bucket>" and the reason. Home never keeps the note as a Home note instead, and never writes to another bucket.
- A missing bucket, a revoked membership or an expired sign-in shows **Reconnect bucket** in the panel, naming what is missing.
- A note about a repository outside the list is refused once the workspace has a team bucket. Only a workspace without a team bucket keeps Home's private notes for new notes.

## Privacy

- The bucket holds only what the protocol defines: the note's Markdown, its author (Hugging Face account, GitHub login, the bot's name for an agent), the item, time, and the suggested comment or review. Agent chats, traces, session titles, credentials and Home addresses never go there.
- Your Hugging Face token stays in the extension's service worker. It goes only to `huggingface.co` and its storage hosts, never to github.com or page code. GitHub pages get notes only as text through the extension's messages.
- Everyone who can read the bucket reads every note. Records are immutable: a note cannot be deleted or edited from Launchpad; a later note can revise it.
- Older Home notes stay on Home and are never exported to the bucket.

## Limits

- Notes refresh every 60 seconds while a GitHub tab is visible, and on Refresh. There is no live stream yet.
- Uploads use Hugging Face's Xet storage, which needs WebAssembly in the extension (its policy allows `'wasm-unsafe-eval'`, which lets WebAssembly compile but not JavaScript `eval`).
- Suggested comments that Home's agents write stay Home Suggestions for your one click; the bucket's suggestions are shown with Insert, not posted by Launchpad.
- No assignment, routing or ownership of items: the bucket only holds notes, suggestions, acknowledgments and results.

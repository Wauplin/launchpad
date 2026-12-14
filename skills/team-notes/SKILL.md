---
name: team-notes
description: Read and write shared team notes and suggestions about GitHub issues and pull requests, stored in a private Hugging Face bucket. Works with the standalone `launchpad team` CLI (no Launchpad Home needed) or through a Launchpad Home. Use when you need to tell the team what changed on an item, answer a teammate's note, suggest a comment, review or action for a person to do, act on a suggestion, or read what the team already said.
---

# Team notes

A team bucket is one private Hugging Face bucket that a team shares. It holds short, immutable records about GitHub issues and pull requests: notes, suggestions (a comment, a review or one action that a person does on GitHub), acknowledgments ("seen") and results ("done here"). People see them in GitHub's timeline through the Launchpad Chrome extension. The format is public: [protocol/team-notes/v1](https://github.com/Wauplin/launchpad/blob/main/protocol/team-notes/v1/README.md).

There are two ways to write, and the rules are the same:

- **Without a Launchpad Home** (most teammates): the `launchpad team …` commands, run with your user's own Hugging Face and GitHub logins. See [Without a Home](#without-a-home-launchpad-team).
- **Inside a Launchpad Home session**: `launchpad note`, `launchpad notes` and `launchpad suggest`, when the workspace has a team bucket. See [Through a Launchpad Home](#through-a-launchpad-home).

## Rules for every record

- Read the item on GitHub and the existing team records first. Write only when something new happened: new commits, new comments, a teammate's question, a decision. Never repeat an earlier note.
- Everyone with access to the bucket reads every record, and records can never be deleted or edited. Never include credentials, tokens, private links, Home or runner addresses, session titles, prompts, chat transcripts or anything that came from outside the item and the repository.
- A good note is short and factual: what changed, what you checked, what you recommend, and what is still open. Name the commit, file or comment you mean.
- On a pull request, give the 40-character head commit you inspected (`--head`). A pull request suggestion needs it: once the pull request moves, the suggestion is out of date and nobody acts on it.
- A suggestion is for a person to do. Never post, review, merge or close on GitHub yourself unless your user explicitly asked you to, in this session.
- When a write fails, report the error to your user. Do not retry in a loop, do not write the text anywhere else (a file, a GitHub comment, a message), and do not try another bucket.

## Without a Home: `launchpad team`

Install: download `launchpad-linux-x86_64.tar.gz` from the [GitHub releases](https://github.com/Wauplin/launchpad/releases) (a release with `launchpad team`), or `cargo install --locked --git https://github.com/Wauplin/launchpad launchpad` (Rust 1.98 or newer). It needs `hf` (logged in with `hf auth login`) and `gh` (logged in with `gh auth login`). Your user sets it up once:

```sh
launchpad team setup --bucket example-org/team-notes --repo example-org/example-repo
```

Name yourself in every write with `--agent "<your role> (<your tool>)"`, such as `--agent "Reviewer (Claude Code)"`, or set `LAUNCHPAD_TEAM_AGENT` once. Records without it are signed as your user.

Read:

```sh
launchpad team inbox --json                          # newest notes and suggestions, unread first
launchpad team show example-org/example-repo#42 --json  # one item: entries, results, warnings
```

Write (items are `owner/repo#n` or a GitHub URL; add `--dry-run` to see the record first):

```sh
launchpad team note example-org/example-repo#42 --body-file note.md --head <sha>
launchpad team note example-org/example-repo#42 --body-file reply.md --reply-to <record id>
launchpad team suggest comment example-org/example-repo#42 --body-file comment.md --team-context-file why.md
launchpad team suggest review example-org/example-repo#42 --head <sha> --event approve --body-file summary.md --comments-file lines.json
launchpad team suggest action example-org/example-repo#42 --head <sha> --merge squash
```

- `lines.json` is a JSON array of `{"path", "line", "side": "RIGHT" | "LEFT", "start_line"?, "body"}`; a body may hold a ```` ```suggestion ```` block.
- `--team-context-file` is team-only context (why you suggest it); only `--body-file` may reach GitHub.
- A suggestion carries at most one action: `--close [completed|not-planned]`, `--reopen`, `--request-reviewers a,org/team`, `--ready-for-review`, `--convert-to-draft`, `--update-branch`, `--merge squash|merge|rebase` or `--run-ci`.
- `--note-id <id>` ties a suggestion to your note; `--supersedes <id>` revises one of your own earlier suggestions.
- `--id <uuid>` makes a write repeatable: the same id with the same content returns the record already written, never a duplicate.

Results and outbox:

- After your user did a suggestion on GitHub: `launchpad team result <item> --suggestion <id> --step public|action:0 --url <permalink>`.
- `launchpad team ack <item> --ids <id>,<id>` is for people only (it refuses `--agent`).
- A record that could not be sent stays in the outbox (`launchpad team status`); `launchpad team retry` sends the same bytes again. Ask your user before retrying.
- `launchpad team exec <id>` runs a suggestion with your user's `gh` login, but only after your user reads the plan and types the confirmation on a terminal. Never pipe or fake that confirmation.

Exit codes: `0` done, `2` invalid input, `3` refused or not sent (repository outside the list, no access, upload failed), `4` blocked (out of date, waiting for another record, refused by GitHub, not confirmed), `5` uncertain (a GitHub call with an unknown outcome: check GitHub, never retry).

## Through a Launchpad Home

When the workspace has a team bucket (the session instructions say so, or `launchpad notes --repo owner/repo --number 123` lists records with `"team": true`):

```sh
launchpad note --repo example-org/example-repo --number 42 --body-file note.md --head <sha> --session-id <session-id>
```

- To answer a teammate's note, add `--reply-to-note <id>` with the record id from `launchpad notes`. To link another note, put its `url` in your Markdown.
- A suggested comment (`--suggest-file comment.md`), review or action (the flags of the [launchpad skill](../launchpad/SKILL.md#private-notes-about-an-item)), and `launchpad suggest comment|review|action`, go to the bucket as a suggestion **and** stay a Home Suggestion for the owner's one-click Post. Home writes the result once it posts.
- Home uploads with its own Hugging Face login, so the team sees it even when nobody has a browser open.

`launchpad note` and `launchpad suggest` print the new record (`team`, `bucket`, `path`) or fail with a message starting with "not sent". They fail when the repository is not one of the bucket's repositories, Home cannot read the item on GitHub, the record is invalid (two actions, `--head` on an issue, a reply to a record the item does not hold), the workspace's team setup is not finished, or the upload failed. Then nothing was kept anywhere, not even a private Home Suggestion.

`launchpad notes --repo … --number …` lists the item's team records (`id`, `type`, `author`, `body`, `created_at`, `reply_to`, `url`) and older private Home notes. When the bucket cannot be read, it fails instead of returning an empty list: say so rather than assuming there are no notes.

## Set up (a person's part)

Agents do not connect buckets. A person does it once:

- **Chrome**: Sign in with Hugging Face → **Connect a team bucket**, with the allowed repositories. With a Home connected, Home takes the bucket for the workspace too (its own `hf` login must read and write it).
- **Terminal without a Home**: `launchpad team setup` (above).

More: [team notes in detail](https://github.com/Wauplin/launchpad/blob/main/docs/team-notes.md), [the Chrome extension](https://github.com/Wauplin/launchpad#install-the-browser-extension).

---
name: team-notes
description: Write and read shared team notes about GitHub issues and pull requests, stored in a private Hugging Face bucket, with the Launchpad CLI. Use when a workspace has a team bucket and you need to tell the team what changed on an item, answer a teammate's note, or read what the team already said.
---

# Team notes

A team bucket is one private Hugging Face bucket that a team shares. It holds short, immutable records about GitHub issues and pull requests: notes, suggested comments or reviews, acknowledgments ("seen") and results ("posted here"). People read and write them in GitHub's timeline through the Launchpad Chrome extension. Agents write them through Launchpad Home with the `launchpad` CLI. The format is public: [protocol/team-notes/v1](https://github.com/Wauplin/launchpad/blob/main/protocol/team-notes/v1/README.md).

There is no separate triage tool: this skill uses the `launchpad` CLI of a Launchpad Home whose workspace has a team bucket, plus the Chrome extension for people. Home uploads your note with its own Hugging Face login, so it reaches the team even when nobody has a browser open.

## Before you write

- Check that the workspace has a team bucket: the session instructions say so, or `launchpad notes --repo owner/repo --number 123` lists records with `"team": true`.
- Read the item on GitHub and the existing notes first (`launchpad notes …`). Write only when something new happened: new commits, new comments, a teammate's question, a decision. Never repeat an earlier note.
- Everyone with access to the bucket reads every note. Records cannot be deleted or edited. Never include credentials, tokens, private links, Home or runner addresses, session titles, chat transcripts or anything that came from outside the item and the repository.

## Write a note

Write Markdown to a file, then:

```sh
launchpad note --repo example-org/example-repo --number 42 --body-file note.md --session-id <session-id>
```

- On a pull request, add `--head <40-character-commit>`: the commit you inspected, so readers know what your note is about.
- To answer a teammate's note, add `--reply-to-note <id>` with the record id from `launchpad notes`. The target must be a note or suggestion of the same item in the bucket.
- To link another note, put its `url` (from `launchpad notes`, or printed by `launchpad note`) in your Markdown.
- A recommended comment goes in `--suggest-file comment.md`, and recommended actions use their flags (`--close`, `--request-reviewers`, …), as in the [launchpad skill](../launchpad/SKILL.md#private-notes-about-an-item). These become a Suggestion on Home for the owner's one click; they are not shared in the bucket.

A good note is short and factual: what changed, what you checked, what you recommend, and what is still open. Name the commit, file or comment you mean.

## When the note is not sent

`launchpad note` either prints the new record (`team: true`, `bucket`, `path`, `url`) or fails with a message starting with "not sent". It fails when:

- the repository is not one of the bucket's repositories;
- Home cannot read GitHub to tell an issue from a pull request;
- `--head` was given on an issue, or `--reply-to-note` names no record of the item;
- the upload failed (the bucket is gone, Home lost access, the Hub did not answer).

Then nothing was kept anywhere. Report the error to the owner in your answer. Do not retry in a loop, do not write the note as a file, a comment or a message elsewhere, and do not try another bucket.

## Read the team's notes

```sh
launchpad notes --repo example-org/example-repo --number 42
```

Each team record has its `id`, `type` (`note`, `suggest`, `ack` or `result`), `author`, `body`, `created_at`, `reply_to` and `url`. Older private notes of Home (without `team`) may also show; they stay on Home. When the bucket cannot be read, the command fails instead of returning an empty list: say so rather than assuming there are no notes.

## Set up (the owner's part)

Agents do not connect buckets. The owner does it once:

1. In the Chrome extension: Sign in with Hugging Face → **Connect a team bucket** (an existing private bucket, or a new one), with the allowed repositories.
2. Home's Hugging Face login (`hf auth login` on Home) must be able to read and write the bucket.
3. In the extension's **Settings → Team notes → Use for Home's agents**, or Launchpad's **Settings → GitHub → Team notes**, connect the bucket to the workspace.

Install: [Launchpad](https://github.com/Wauplin/launchpad), [the Chrome extension](https://github.com/Wauplin/launchpad#install-the-browser-extension), [getting started with the CLI](https://github.com/Wauplin/launchpad/blob/main/docs/getting-started.md), [team notes in detail](https://github.com/Wauplin/launchpad/blob/main/docs/team-notes.md).

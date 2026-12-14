# Team notes protocol, version 1

Team notes are a shared journal about GitHub issues and pull requests, kept in one private Hugging Face storage bucket per team. Every member who can read the bucket reads every record; there is no per-record audience. Launchpad (the Chrome extension, Home and its agents) writes and reads this format, and any other client may too: this folder is the contract.

- `schema.json`: a JSON Schema (draft 2020-12) of one record. It describes shapes; the rules below that relate two fields (a head on pull requests only, which actions combine) are checked by the validators and covered by the fixtures.
- `fixtures/valid.json`: records that every client accepts, each with its bucket path. Each `text` is in canonical form: a client that parses it and writes it again produces the same bytes.
- `fixtures/invalid.json`: records that every client refuses, each with one defect and the error class a client reports (`size`, `json`, `version`, `envelope`, `data`, `path`).
- `fixtures/reduce.json`: sets of records of one item and the state a client derives from them, in any order.

Implementations in this repository: `extension/src/team/protocol.ts` (TypeScript, used by the Chrome extension) and `crates/github/src/team_protocol.rs` (Rust, used by Home). Both run the fixtures in their tests.

## Storage

- One record is one object in the bucket, written once and never changed or deleted by clients. Buckets let any writer overwrite or delete objects, so immutability is a rule of clients, not a guarantee: a client that sees a known object change or disappear warns about it.
- A record is UTF-8 JSON, at most 64 KiB, in canonical form: two-space indentation, keys in the order of this page, LF line ends and a final newline.
- There is no index, shared file or team configuration in the bucket. Which bucket a client uses and which repositories it allows are local settings of each client, never read from the bucket.
- Nothing else goes in the bucket except a `README.md` (and an optional copy of this page) at its root that explains what it is.

## Path

```text
v1/items/{owner}/{repo}/{number}/{at}.{hf}.{type}.{id}.json
```

- `{owner}/{repo}`: the GitHub repository of `item.repo`, lowercase. Only github.com repositories. Owner `[a-z0-9-]+`, name `[a-z0-9_.-]+` (not `.` or `..`).
- `{number}`: `item.number` in decimal, without leading zeros.
- `{at}`: `at` without `-`, `:` and `.`, for example `20261214T090000000Z`.
- `{hf}`: `by.hf`, spelled as Hugging Face spells it (`[A-Za-z0-9_-]+`).
- `{type}` and `{id}`: the record's.

A client checks that the path and the record agree, and refuses a record whose path does not match. A client never derives a network address from a record's content.

## Record

Every record has exactly these keys, in this order:

| Key | Value |
|---|---|
| `v` | `1`. A record with another version is shown as unsupported, not read. |
| `id` | A fresh lowercase UUID version 4 for every record. |
| `type` | `note`, `suggest`, `ack` or `result`. |
| `at` | When it was written, UTC, `YYYY-MM-DDTHH:MM:SS.sssZ` (exactly three fractional digits). |
| `by` | `{hf, github, agent?}`: the writer's Hugging Face account, the GitHub login of the person behind it, and for work delegated to an agent its label (which names the tool, for example `Reviewer (Launchpad)`). No `agent` means the person wrote it. |
| `item` | `{repo, number, kind}`: `owner/name` on github.com, a positive number, `pr` or `issue`. |
| `data` | The type's object below, with exactly its keys. |

Authors and dates are claims of the writer: the bucket does not prove who wrote a record. Clients show them as written and never grant a permission because of them.

General rules: unknown keys, duplicate keys, wrong types, empty required strings and numbers above 2^53 − 1 make a record invalid. Writers write whole numbers as plain digits; a reader takes a whole number written with a fraction or an exponent (`42.0`) as that number, like JSON in JavaScript, and refuses any other. The 64 KiB limit counts the bytes of the written record, and a writer checks it before uploading. References are full IDs of records of the same item.

### `note`

`{text, replyTo?, head?}`: a Markdown observation shared with the team. `replyTo` names the note or suggestion it answers. `head` is the 40-character lowercase commit a pull request was at when the note was written (never on an issue).

### `suggest`

`{teamContext?, noteId?, supersedes?, head?, public?, actions}`: a proposed GitHub action. `teamContext` is Markdown for the team only. `noteId` names the note it belongs to. `supersedes` names an earlier suggestion of the same principal (the same `by.hf` and `by.agent`) that this one revises; two revisions of one suggestion are both kept as alternatives. `head` is required on a pull request and forbidden on an issue.

`public` is the only text that may reach GitHub, and only when a person posts it:

- `{kind: "comment", body, replyTo?}`: `replyTo` is `issuecomment-<n>`, or on a pull request `discussion_r<n>`.
- `{kind: "review", event, body, lines}` (pull requests only): `event` is `COMMENT`, `APPROVE` or `REQUEST_CHANGES`; `body` may be empty only with lines or with `APPROVE`; each line is `{path, line, side, body, startLine?}` with a relative path, a positive line, `side` `LEFT` or `RIGHT`, a non-empty body and `startLine` not above `line`.

`actions` holds at most one action. It is empty only when `public` is set. Each action is an object with `op` and exactly its parameters:

| `op` | Parameters | Allowed |
|---|---|---|
| `close` | `reason?`: `completed` or `not-planned`, issues only | alone, or with a comment |
| `reopen` | none | alone, or with a comment |
| `reviewers` | `users`, `teams`: arrays of GitHub logins and `org/team` slugs, at least one entry in total | pull requests; alone or with a comment or review |
| `ready`, `draft`, `update` | none | pull requests; alone |
| `merge` | `method`: `squash`, `merge` or `rebase` | pull requests; alone, or with an `APPROVE` review |
| `ci` | none | pull requests; alone |

### `ack`

`{ids}`: a person saw these 1 to 100 distinct notes or suggestions. It means "seen" and nothing else: it assigns nothing and triggers nothing. Only people acknowledge: an `ack` with `by.agent` is invalid.

### `result`

`{suggestion, step, url}`: one GitHub action of a suggestion that a person confirmed done. `step` is `public` or `action:0`. `url` is a github.com link to the item (a permalink of the posted comment or review, or the item itself for a state change).

## Reading

A client reads the objects under an item's prefix (following every page of the listing), validates each one against its path, and derives the item's state:

- Invalid records and records of another version are left out, with a warning naming the path.
- Two records with the same ID and the same bytes count once; with different bytes both are quarantined (left out, with a warning).
- A record whose reference names no record of the item yet stays pending: shown as waiting for its target, never acted on.
- A `supersedes` that names another principal's suggestion, and reference cycles, are quarantined.
- Order: a referenced record comes before the records that reference it; otherwise by the bucket's `uploadedAt`, then by ID. A difference of more than five minutes between `at` and `uploadedAt` is shown as a clock warning.
- Acknowledgments merge per person, as the union of the IDs they saw.
- Results are grouped per suggestion and step; identical results (same suggestion, step and URL) count once.
- A client that saw an object before warns when its content hash changed or when it disappeared. A client that never saw the earlier content cannot detect a rewrite.

## Writing

- Check the bucket and its access before writing. When the upload fails, the record was not sent: say so. Never keep it somewhere else instead, and never switch to another bucket on your own.
- Retrying an upload sends the same bytes with the same ID. Never repeat a GitHub action automatically.
- Only `public` text may reach GitHub, and only on a person's click. Never copy `teamContext` or note text into it.
- Keep credentials, private links, agent conversations, session logs and unrelated discussion out of records.

// Writes valid.json, invalid.json and reduce.json next to this file: `node protocol/team-notes/v1/fixtures/generate.mjs`.
// Plain Node, no dependency, independent of the implementations: records are object literals in canonical key order,
// printed with two-space indentation and a final newline. Identities and items are illustrative.
import { writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const text = (record) => JSON.stringify(record, null, 2) + "\n";
const id = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
const HEAD = "0123456789abcdef0123456789abcdef01234567";
const PR = { repo: "example-org/example-repo", number: 42, kind: "pr" };
const ISSUE = { repo: "example-org/example-repo", number: 7, kind: "issue" };
const ALICE = { hf: "alice", github: "alice" };
const BOB = { hf: "bob-hf", github: "Bob" };
const BOB_AGENT = { hf: "bob-hf", github: "Bob", agent: "Reviewer (Launchpad)" };

const record = (n, type, at, by, item, data) => ({ v: 1, id: id(n), type, at, by, item, data });
const pathOf = (r) => {
  const [owner, name] = r.item.repo.toLowerCase().split("/");
  return `v1/items/${owner}/${name}/${r.item.number}/${r.at.replace(/[-:.]/g, "")}.${r.by.hf}.${r.type}.${r.id}.json`;
};
const entry = (name, r) => ({ name, path: pathOf(r), text: text(r) });

// Valid records.
const note = record(1, "note", "2026-12-14T09:00:00.000Z", BOB_AGENT, PR, { text: "Reproduced offline. The new test passes at this head.", head: HEAD });
const suggest = record(2, "suggest", "2026-12-14T09:01:00.000Z", BOB_AGENT, PR, { noteId: id(1), head: HEAD, public: { kind: "review", event: "APPROVE", body: "Thanks for the regression test!", lines: [] }, actions: [{ op: "merge", method: "squash" }] });
const ack = record(3, "ack", "2026-12-14T09:02:00.000Z", ALICE, PR, { ids: [id(1), id(2)] });
const result = record(4, "result", "2026-12-14T09:03:00.000Z", ALICE, PR, { suggestion: id(2), step: "public", url: "https://github.com/example-org/example-repo/pull/42#pullrequestreview-999" });
const reply = record(5, "note", "2026-12-14T09:04:00.000Z", ALICE, PR, { text: "Agreed, but let's wait for CI on **Windows**.\n\n- [ ] check logs", replyTo: id(1) });
const issueNote = record(6, "note", "2026-12-14T10:00:00.000Z", ALICE, ISSUE, { text: "Duplicate of an older report, I think. Ünïcödé ✓" });
const closeComment = record(7, "suggest", "2026-12-14T10:01:00.000Z", BOB_AGENT, ISSUE, { teamContext: "Same stack trace as #3.", noteId: id(6), public: { kind: "comment", body: "Closing as a duplicate of #3, thanks for the report!", replyTo: "issuecomment-123" }, actions: [{ op: "close", reason: "not-planned" }] });
const reviewLines = record(8, "suggest", "2026-12-14T09:05:00.000Z", BOB_AGENT, PR, { supersedes: id(2), head: HEAD, public: { kind: "review", event: "REQUEST_CHANGES", body: "", lines: [{ path: "src/app.py", line: 12, side: "RIGHT", body: "```suggestion\nreturn None\n```", startLine: 10 }] }, actions: [] });
const reviewers = record(9, "suggest", "2026-12-14T09:06:00.000Z", BOB, PR, { head: HEAD, actions: [{ op: "reviewers", users: ["alice"], teams: ["example-org/maintainers"] }] });
const ci = record(10, "suggest", "2026-12-14T09:07:00.000Z", BOB, PR, { head: HEAD, actions: [{ op: "ci" }] });
const reopen = record(11, "suggest", "2026-12-14T10:02:00.000Z", ALICE, ISSUE, { public: { kind: "comment", body: "Reopening: it happens again." }, actions: [{ op: "reopen" }] });
const resultAction = record(12, "result", "2026-12-14T10:03:00.000Z", ALICE, ISSUE, { suggestion: id(7), step: "action:0", url: "https://github.com/example-org/example-repo/issues/7" });
const upper = record(13, "note", "2026-12-14T09:08:00.000Z", { hf: "Carol_X", github: "carol-x" }, { repo: "Example-Org/Example.Repo", number: 9001, kind: "issue" }, { text: "Mixed case repository names are lowercase in paths." });

const valid = [
  entry("note on a pull request by an agent", note),
  entry("suggestion: approve and merge", suggest),
  entry("acknowledgment", ack),
  entry("result of a posted review", result),
  entry("reply to a note", reply),
  entry("note on an issue", issueNote),
  entry("suggestion: comment and close an issue", closeComment),
  entry("suggestion: review with a line range, revising another", reviewLines),
  entry("suggestion: request reviewers", reviewers),
  entry("suggestion: run CI", ci),
  entry("suggestion: comment and reopen", reopen),
  entry("result of an action", resultAction),
  entry("mixed case names", upper),
];

// Invalid records: one defect each.
const clone = (r) => JSON.parse(JSON.stringify(r));
const bad = [];
const add = (name, error, r, opts = {}) => bad.push({ name, error, path: opts.path ?? pathOf(r), text: opts.text ?? text(r) });
const mutate = (base, name, error, f, opts) => { const r = clone(base); f(r); add(name, error, r, opts); };

add("not JSON", "json", note, { text: "{\"v\": 1,\n" });
add("an array", "json", note, { text: "[]\n" });
add("a duplicate key", "json", note, { text: text(note).replace('"type": "note",', '"type": "note",\n  "type": "note",') });
add("a duplicate key in data", "json", note, { text: text(note).replace('"text": "', '"head": "x",\n    "text": "') });
add("larger than 64 KiB", "size", note, { text: text({ ...note, data: { text: "x".repeat(70_000) } }) });
mutate(note, "version 2", "version", (r) => { r.v = 2; });
mutate(note, "an unknown top-level key", "envelope", (r) => { r.extra = true; });
mutate(note, "a missing data", "envelope", (r) => { delete r.data; });
mutate(note, "an uppercase id", "envelope", (r) => { r.id = "ABCDEF00-0000-4000-8000-000000000001"; }, { path: pathOf(note) });
mutate(note, "a UUID that is not version 4", "envelope", (r) => { r.id = "00000000-0000-1000-8000-000000000001"; });
mutate(note, "a date without milliseconds", "envelope", (r) => { r.at = "2026-12-14T09:00:00Z"; }, { path: pathOf(note) });
mutate(note, "an impossible date", "envelope", (r) => { r.at = "2026-02-30T09:00:00.000Z"; });
mutate(note, "an unknown type", "envelope", (r) => { r.type = "task"; }, { path: pathOf(note) });
mutate(note, "an empty Hugging Face account", "envelope", (r) => { r.by.hf = ""; }, { path: pathOf(note) });
mutate(note, "an unknown key in by", "envelope", (r) => { r.by.email = "alice@example.com"; });
mutate(note, "an empty agent label", "envelope", (r) => { r.by.agent = ""; });
mutate(note, "an unsafe item number", "envelope", (r) => { r.item.number = 9007199254740993; }, { text: text(note).replace('"number": 42', '"number": 9007199254740993'), path: pathOf(note).replace("/42/", "/9007199254740993/") });
mutate(note, "a zero item number", "envelope", (r) => { r.item.number = 0; });
mutate(note, "an unknown item kind", "envelope", (r) => { r.item.kind = "discussion"; });
mutate(note, "a repository without owner", "envelope", (r) => { r.item.repo = "example-repo"; }, { path: pathOf(note) });
mutate(note, "an empty note text", "data", (r) => { r.data.text = "  "; });
mutate(note, "an unknown key in note data", "data", (r) => { r.data.audience = "me"; });
mutate(note, "a short head", "data", (r) => { r.data.head = "abc123"; });
mutate(issueNote, "a head on an issue note", "data", (r) => { r.data.head = HEAD; });
mutate(reply, "a reply to an id that is not a UUID", "data", (r) => { r.data.replyTo = "note-1"; });
mutate(suggest, "a pull request suggestion without head", "data", (r) => { delete r.data.head; });
mutate(closeComment, "an issue suggestion with a head", "data", (r) => { r.data.head = HEAD; });
mutate(suggest, "no public text and no action", "data", (r) => { delete r.data.public; r.data.actions = []; });
mutate(suggest, "two actions", "data", (r) => { r.data.actions = [{ op: "merge", method: "squash" }, { op: "ci" }]; });
mutate(suggest, "merge after a COMMENT review", "data", (r) => { r.data.public.event = "COMMENT"; r.data.public.body = "Looks fine."; });
mutate(suggest, "an unknown merge method", "data", (r) => { r.data.actions = [{ op: "merge", method: "fast-forward" }]; });
mutate(suggest, "an extra key on an action", "data", (r) => { r.data.actions = [{ op: "merge", method: "squash", sha: HEAD }]; });
mutate(closeComment, "close with a review", "data", (r) => { r.data.public = { kind: "review", event: "COMMENT", body: "x", lines: [] }; });
mutate(closeComment, "a review on an issue", "data", (r) => { r.data.public = { kind: "review", event: "APPROVE", body: "", lines: [] }; r.data.actions = []; });
mutate(suggest, "a close reason on a pull request", "data", (r) => { delete r.data.public; r.data.actions = [{ op: "close", reason: "completed" }]; });
mutate(suggest, "ci with a comment", "data", (r) => { r.data.public = { kind: "comment", body: "Running CI." }; r.data.actions = [{ op: "ci" }]; });
mutate(closeComment, "ready on an issue", "data", (r) => { delete r.data.public; r.data.actions = [{ op: "ready" }]; });
mutate(reviewers, "reviewers without anyone", "data", (r) => { r.data.actions = [{ op: "reviewers", users: [], teams: [] }]; });
mutate(suggest, "an empty COMMENT review", "data", (r) => { r.data.public = { kind: "review", event: "COMMENT", body: "", lines: [] }; r.data.actions = []; });
mutate(reviewLines, "a line comment with an absolute path", "data", (r) => { r.data.public.lines[0].path = "/etc/passwd"; });
mutate(reviewLines, "a line comment with a dot segment", "data", (r) => { r.data.public.lines[0].path = "src/../secrets"; });
mutate(reviewLines, "a start line after the line", "data", (r) => { r.data.public.lines[0].startLine = 13; });
mutate(reviewLines, "a line comment on a middle side", "data", (r) => { r.data.public.lines[0].side = "BOTH"; });
mutate(closeComment, "a reply target that is not a comment id", "data", (r) => { r.data.public.replyTo = "https://example.com/x"; });
mutate(closeComment, "a review thread reply on an issue", "data", (r) => { r.data.public.replyTo = "discussion_r5"; });
mutate(ack, "an empty acknowledgment", "data", (r) => { r.data.ids = []; });
mutate(ack, "an acknowledgment with a repeated id", "data", (r) => { r.data.ids = [id(1), id(1)]; });
mutate(ack, "an acknowledgment by an agent", "data", (r) => { r.by.agent = "Reviewer (Launchpad)"; });
mutate(ack, "an acknowledgment of 101 records", "data", (r) => { r.data.ids = Array.from({ length: 101 }, (_, i) => id(1000 + i)); });
mutate(result, "a result step that is not known", "data", (r) => { r.data.step = "action:1"; });
mutate(result, "a result linking another item", "data", (r) => { r.data.url = "https://github.com/example-org/example-repo/pull/43"; });
mutate(result, "a result linking another site", "data", (r) => { r.data.url = "https://example.com/example-org/example-repo/pull/42"; });
add("a path of another item", "path", note, { path: pathOf(note).replace("/42/", "/43/") });
add("a path with an uppercase owner", "path", note, { path: pathOf(note).replace("example-org", "Example-Org") });
add("a path with another author", "path", note, { path: pathOf(note).replace(".bob-hf.", ".alice.") });
add("a path with another time", "path", note, { path: pathOf(note).replace("T090000000Z", "T090000001Z") });
add("a path with another type", "path", note, { path: pathOf(note).replace(".note.", ".suggest.") });
add("a path outside v1/items", "path", note, { path: pathOf(note).replace("v1/items/", "v1/other/") });
add("a path with a leading zero number", "path", note, { path: pathOf(note).replace("/42/", "/042/") });
add("a path without the json suffix", "path", note, { path: pathOf(note).replace(/\.json$/, "") });

// Reduction scenarios.
const r = (rec, uploadedAt, hash) => ({ path: pathOf(rec), text: text(rec), uploadedAt: uploadedAt ?? rec.at, ...(hash ? { hash } : {}) });
const n20 = record(20, "note", "2026-12-14T08:00:00.000Z", ALICE, PR, { text: "First." });
const n21 = record(21, "note", "2026-12-14T08:01:00.000Z", BOB, PR, { text: "Second, answering the first.", replyTo: id(20) });
const s22 = record(22, "suggest", "2026-12-14T08:02:00.000Z", BOB_AGENT, PR, { noteId: id(20), head: HEAD, public: { kind: "comment", body: "Thanks!" }, actions: [] });
const s23 = record(23, "suggest", "2026-12-14T08:03:00.000Z", BOB_AGENT, PR, { supersedes: id(22), head: HEAD, public: { kind: "comment", body: "Thanks a lot!" }, actions: [] });
const s24 = record(24, "suggest", "2026-12-14T08:04:00.000Z", ALICE, PR, { supersedes: id(22), head: HEAD, public: { kind: "comment", body: "Not mine to revise." }, actions: [] });
const a25 = record(25, "ack", "2026-12-14T08:05:00.000Z", ALICE, PR, { ids: [id(20), id(21)] });
const a26 = record(26, "ack", "2026-12-14T08:06:00.000Z", ALICE, PR, { ids: [id(21), id(23)] });
const res27 = record(27, "result", "2026-12-14T08:07:00.000Z", ALICE, PR, { suggestion: id(23), step: "public", url: "https://github.com/example-org/example-repo/pull/42#issuecomment-5" });
const res28 = record(28, "result", "2026-12-14T08:08:00.000Z", BOB, PR, { suggestion: id(23), step: "public", url: "https://github.com/example-org/example-repo/pull/42#issuecomment-5" });
const n29 = record(29, "note", "2026-12-14T08:09:00.000Z", BOB, PR, { text: "Answering a note we do not have yet.", replyTo: id(99) });
const res30 = record(30, "result", "2026-12-14T08:10:00.000Z", ALICE, PR, { suggestion: id(98), step: "public", url: "https://github.com/example-org/example-repo/pull/42" });
const n31 = record(31, "note", "2026-12-14T08:11:00.000Z", ALICE, PR, { text: "Written with a fast clock." });
const dupA = record(32, "note", "2026-12-14T08:12:00.000Z", ALICE, PR, { text: "One text." });
const dupB = record(32, "note", "2026-12-14T08:12:00.000Z", ALICE, PR, { text: "Another text with the same id." });
const c33 = record(33, "note", "2026-12-14T08:13:00.000Z", ALICE, PR, { text: "Cycle A", replyTo: id(34) });
const c34 = record(34, "note", "2026-12-14T08:14:00.000Z", ALICE, PR, { text: "Cycle B", replyTo: id(33) });
const other = record(35, "note", "2026-12-14T08:15:00.000Z", ALICE, { ...PR, number: 43 }, { text: "Another item." });
const n36 = record(36, "note", "2026-12-14T08:16:00.000Z", ALICE, PR, { text: "Replaced in the bucket." });
const v2 = { ...record(37, "note", "2026-12-14T08:17:00.000Z", ALICE, PR, { text: "From the future." }), v: 2 };
const early = record(38, "note", "2026-12-14T07:00:00.000Z", BOB, PR, { text: "Uploaded late, answers the first.", replyTo: id(20) });

const reduce = [
  {
    name: "a conversation, a revision, acknowledgments and results",
    item: { repo: "example-org/example-repo", number: 42 },
    records: [r(n20), r(n21), r(s22), r(s23), r(a25), r(a26), r(res27), r(res28)],
    expect: { order: [id(20), id(21), id(22), id(23)], pending: [], quarantined: [], seen: { alice: [id(20), id(21), id(23)] }, revisedBy: { [id(22)]: [id(23)] }, results: { [id(23)]: [{ step: "public", url: "https://github.com/example-org/example-repo/pull/42#issuecomment-5" }] }, warnings: [] },
  },
  {
    name: "missing targets stay pending, references sort before replies",
    item: { repo: "example-org/example-repo", number: 42 },
    records: [r(n20), r(early, "2026-12-14T07:00:00.000Z"), r(n29), r(res30)],
    expect: { order: [id(20), id(38), id(29)], pending: [id(29), id(30)], quarantined: [], seen: {}, revisedBy: {}, results: {}, warnings: [] },
  },
  {
    name: "revisions by another principal, duplicate ids, cycles, other items and versions are left out",
    item: { repo: "example-org/example-repo", number: 42 },
    records: [r(n20), r(s22), r(s24), r(dupA), r(dupB), r(c33), r(c34), r(other), r(v2), { path: "v1/items/example-org/example-repo/42/garbage.json", text: "nope", uploadedAt: "2026-12-14T08:00:00.000Z" }],
    expect: { order: [id(20), id(22)], pending: [], quarantined: [id(24), id(32), id(33), id(34), id(35)], seen: {}, revisedBy: {}, results: {}, warnings: ["cross-item", "cycle", "cycle", "duplicate", "invalid", "principal", "version"] },
  },
  {
    name: "clock skew, a changed object and a vanished one",
    item: { repo: "example-org/example-repo", number: 42 },
    records: [r(n20, null, "h20"), r(n31, "2026-12-14T08:00:00.000Z", "h31"), r(n36, null, "new")],
    previous: { [pathOf(n20)]: "h20", [pathOf(n36)]: "old", "v1/items/example-org/example-repo/42/20261214T060000000Z.alice.note.00000000-0000-4000-8000-000000000097.json": "gone" },
    expect: { order: [id(20), id(31)], pending: [], quarantined: [id(36)], seen: {}, revisedBy: {}, results: {}, warnings: ["changed", "skew", "vanished"] },
  },
];

writeFileSync(join(here, "valid.json"), JSON.stringify(valid, null, 2) + "\n");
writeFileSync(join(here, "invalid.json"), JSON.stringify(bad, null, 2) + "\n");
writeFileSync(join(here, "reduce.json"), JSON.stringify(reduce, null, 2) + "\n");
console.log(`${valid.length} valid, ${bad.length} invalid, ${reduce.length} reductions`);

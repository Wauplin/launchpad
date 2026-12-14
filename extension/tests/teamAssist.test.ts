import { test } from "node:test";
import assert from "node:assert/strict";
import { controlLabels, insertText, plan, resultLink, sameText, stateShows } from "../src/team/assist.ts";

const head = "a".repeat(40);

test("a suggestion is current only at its head; issues need no head", () => {
  const s = { public: { kind: "comment" as const, body: "Thanks!" }, actions: [{ op: "close" as const }], head, results: [] };
  assert.equal(plan(s, false, head).state, "ready");
  assert.equal(plan(s, false, "b".repeat(40)).state, "stale");
  assert.equal(plan(s, false, undefined).state, "unchecked");
  assert.equal(plan({ ...s, head: null }, true, undefined).state, "ready");
  assert.deepEqual(plan(s, false, head).steps.map((x) => x.step), ["public", "action:0"]);
  assert.deepEqual(plan({ ...s, results: [{ step: "public" }] }, false, head).steps.map((x) => x.what), ["close without merging"]);
});

test("Insert writes only the public text, with a link line for a conversation reply", () => {
  assert.equal(insertText("o/r", 3, { kind: "comment", body: "Yes." }), "Yes.");
  assert.equal(insertText("o/r", 3, { kind: "comment", body: "Yes.", replyTo: "issuecomment-9" }), "> In reply to https://github.com/o/r/issues/3#issuecomment-9\n\nYes.");
  assert.equal(insertText("o/r", 3, { kind: "comment", body: "Yes.", replyTo: "discussion_r9" }), "Yes.");
});

test("a posted comment is recognized by its text, rendered or not", () => {
  assert.ok(sameText("Thanks for adding the offline regression test! Edited a bit.", "Thanks for **adding** the offline regression test!"));
  assert.ok(!sameText("Something else entirely", "Thanks for adding the offline regression test!"));
  assert.ok(!sameText("anything", "  "));
});

test("pasted result links must be this item's", () => {
  assert.equal(resultLink("https://github.com/O/R/pull/3#issuecomment-5", "o/r", 3), "https://github.com/O/R/pull/3#issuecomment-5");
  assert.equal(resultLink("https://github.com/o/r/pull/3/files#r55", "o/r", 3), "https://github.com/o/r/pull/3#r55");
  for (const bad of ["https://github.com/o/r/pull/4", "https://github.com/x/r/pull/3", "https://evil.example/o/r/pull/3", "https://github.com/o/r/pull/3?x=1"]) assert.equal(resultLink(bad, "o/r", 3), null, bad);
});

test("GitHub's own controls are named per action, and states confirm what they can", () => {
  assert.ok(controlLabels({ op: "merge", method: "squash" }).test("Squash and merge"));
  assert.ok(!controlLabels({ op: "merge", method: "squash" }).test("Rebase and merge"));
  assert.ok(controlLabels({ op: "close" }).test("Close pull request"));
  assert.equal(stateShows({ op: "close" }, "Closed"), true);
  assert.equal(stateShows({ op: "merge", method: "squash" }, "Open"), false);
  assert.equal(stateShows({ op: "reviewers", users: ["a"], teams: [] }, "Open"), null);
});

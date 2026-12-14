import { test } from "node:test";
import assert from "node:assert/strict";
import { bucketId, itemOfUrl, newBucketBody, readme, repoList } from "../src/team/inputs.ts";

test("bucket ids accept namespace/name and the Hub's URLs only", () => {
  assert.equal(bucketId(" my-org/team-notes "), "my-org/team-notes");
  assert.equal(bucketId("https://huggingface.co/buckets/alice/notes/"), "alice/notes");
  assert.equal(bucketId("hf://buckets/alice/notes"), "alice/notes");
  for (const bad of ["notes", "a/b/c", "a/..", "../b", "a/ b", "https://example.com/buckets/a/b", ""]) assert.throws(() => bucketId(bad), bad);
});

test("repository lists are lowercase, deduplicated and refuse anything else", () => {
  assert.deepEqual(repoList(["Example-Org/Repo, example-org/repo", "https://github.com/a/b.c\nx/y"]), ["example-org/repo", "a/b.c", "x/y"]);
  for (const bad of [[""], ["owner"], ["a/b/c"], ["a/.."], ["a b/c"]]) assert.throws(() => repoList(bad), String(bad));
});

test("item URLs name github.com pull requests and issues only", () => {
  assert.deepEqual(itemOfUrl("https://github.com/Example-Org/repo/pull/42/files#diff"), { repo: "Example-Org/repo", number: 42, kind: "pr" });
  assert.deepEqual(itemOfUrl("https://github.com/o/r/issues/7"), { repo: "o/r", number: 7, kind: "issue" });
  for (const bad of ["https://github.com/o/r", "https://github.com/o/r/discussions/3", "https://gitlab.com/o/r/issues/1", "nope"]) assert.equal(itemOfUrl(bad), null);
});

test("the bucket README links the project, the skill, the CLI and the extension install", () => {
  const text = readme("example-org/team-notes");
  for (const link of ["https://github.com/Wauplin/launchpad", "skills/team-notes/SKILL.md", "docs/team-notes.md#without-a-home-the-launchpad-team-cli", "#install-the-browser-extension", "PROTOCOL.md"]) assert.ok(text.includes(link), link);
});

test("a new bucket is asked for as private, with the Hub's own field", () => {
  assert.deepEqual(newBucketBody(), { visibility: "private", description: "Launchpad team notes" });
});

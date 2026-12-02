import assert from "node:assert/strict";
import { test } from "node:test";
import { shortRefs } from "../src/lib/githubRefs.ts";

test("short GitHub references need a word boundary and GitHub's characters", () => {
  assert.deepEqual(shortRefs("See huggingface/huggingface_hub#5516, then a/b.js#3.").map((r) => [r.repo, r.number, r.url]), [
    ["huggingface/huggingface_hub", 5516, "https://github.com/huggingface/huggingface_hub/issues/5516"],
    ["a/b.js", 3, "https://github.com/a/b.js/issues/3"],
  ]);
  for (const none of ["https://example.com/o/r#3", "x.y/o/r#4", "mail@o/r#5", "o/r#6abc", "o/r#0", "o/r#07", "-o/r#8", "o/..#9", "_o/r#10", "o/r#"]) {
    assert.deepEqual(shortRefs(none), [], none);
  }
});

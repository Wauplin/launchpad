import assert from "node:assert/strict";
import { test } from "node:test";
const { settingsPages } = await import("../src/features/settings/nav.ts");

const pages = (q) => settingsPages(q).groups.flatMap((g) => g.items.map((e) => e.label));

test("the Settings search finds each secret on the page of what uses it", () => {
  assert.ok(pages("slack").includes("Slack"));
  assert.ok(pages("xoxp").includes("Slack"));
  for (const q of ["token", "mcp", "vault"]) assert.ok(pages(q).includes("Tools"), q);
  for (const q of ["login", "claude"]) assert.ok(pages(q).includes("Profiles"), q);
  for (const q of ["git", "email"]) assert.ok(pages(q).includes("GitHub"), q);
});

test("groups are by subject, with Devices always listed", () => {
  const groups = settingsPages("").groups.map((g) => g.group);
  assert.deepEqual(groups.slice(0, 3), ["Agents", "Integrations", "Machines"]);
  assert.ok(pages("").includes("Devices"));
  assert.ok(!pages("").some((l) => /Credentials/.test(l)));
});

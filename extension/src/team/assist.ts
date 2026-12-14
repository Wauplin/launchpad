// Pure parts of the assisted GitHub actions of a team suggestion (no Chrome, no DOM): which steps a person still has
// to do, whether the suggestion is still current (its head against the pull request's head now), the text Insert
// writes, how a posted comment is recognized on the page, and which of GitHub's own controls does an action. Tested in
// tests/teamAssist.test.ts. The extension never posts, clicks or submits: it fills GitHub's forms on a click, points at
// GitHub's controls, then checks what the person did before it records a result.

import type { TeamAction, TeamPublic } from "../shared/messages";

export type Step = "public" | "action:0";

/** What a suggestion still needs, given its results and the pull request's head now (`undefined`: not known). */
export type Plan = {
  /** `stale`: the pull request moved since the suggestion; `unchecked`: the head could not be read (the person checks
   * it); `ready`: the same head, or an issue. */
  state: "ready" | "stale" | "unchecked";
  steps: { step: Step; what: string }[];
};

export function plan(s: { public: TeamPublic | null; actions: TeamAction[]; head: string | null; results: { step: string }[] }, issue: boolean, headNow: string | null | undefined): Plan {
  const done = (step: Step) => s.results.some((r) => r.step === step);
  const steps: Plan["steps"] = [];
  if (s.public && !done("public")) steps.push({ step: "public", what: s.public.kind === "review" ? "post the review" : s.public.replyTo ? "post the reply" : "post the comment" });
  const a = s.actions[0];
  if (a && !done("action:0")) steps.push({ step: "action:0", what: actionWords(a, issue) });
  const state = issue || !s.head ? "ready" : headNow == null ? "unchecked" : headNow.toLowerCase() === s.head.toLowerCase() ? "ready" : "stale";
  return { state, steps };
}

/** Pure: an action in words. */
export function actionWords(a: TeamAction, issue: boolean): string {
  switch (a.op) {
    case "close": return issue ? (a.reason === "not-planned" ? "close as not planned" : a.reason === "completed" ? "close as completed" : "close") : "close without merging";
    case "reopen": return "reopen";
    case "reviewers": return `request reviews from ${[...a.users, ...a.teams].join(", ")}`;
    case "ready": return "mark ready for review";
    case "draft": return "convert to draft";
    case "update": return "update the branch";
    case "merge": return `merge (${a.method})`;
    case "ci": return "approve the waiting CI runs";
  }
}

/** Pure: the text Insert writes for a comment: a reply to a conversation comment starts with a line that links it (a
 * review thread's reply goes into that thread instead). Only `public.body` reaches GitHub. */
export function insertText(repo: string, number: number, p: Extract<TeamPublic, { kind: "comment" }>): string {
  return p.replyTo?.startsWith("issuecomment-") ? `> In reply to https://github.com/${repo}/issues/${number}#${p.replyTo}\n\n${p.body}` : p.body;
}

/** Pure: the letters and digits of a text, lowercase: rendered Markdown and its source compare alike. */
const letters = (s: string) => s.toLowerCase().replace(/```suggestion[\s\S]*?```/g, " ").replace(/[^\p{L}\p{N}]+/gu, "");

/** Pure: whether a comment shown on the page (its rendered text) is the suggested text: the first 60 letters and digits
 * of the suggestion (the whole text when shorter) appear in it. An empty suggestion text matches nothing. */
export function sameText(shown: string, body: string): boolean {
  const want = letters(body).slice(0, 60);
  return want.length >= 3 && letters(shown).includes(want);
}

/** Pure: a link a person pastes as the result of a step: a github.com link of this very item (a comment, a review, a
 * thread comment, or the item itself for a state change), without query. */
export function resultLink(link: string, repo: string, number: number): string | null {
  const s = link.trim();
  const m = s.match(/^https:\/\/github\.com\/([^/]+\/[^/]+)\/(?:pull|issues)\/(\d+)(?:\/files)?(#[A-Za-z0-9_-]{1,200})?$/);
  if (!m || m[1]!.toLowerCase() !== repo.toLowerCase() || Number(m[2]) !== number) return null;
  return s.replace("/files#", "#");
}

/** Pure: the labels of GitHub's own controls for an action, to point at them (never clicked). */
export function controlLabels(a: TeamAction): RegExp {
  switch (a.op) {
    case "close": return /^(close (issue|pull request)|close with comment|close as (completed|not planned))$/i;
    case "reopen": return /^(reopen( issue| pull request)?|reopen with comment)$/i;
    case "reviewers": return /^(reviewers|request|select reviewers)$/i;
    case "ready": return /^ready for review$/i;
    case "draft": return /^convert to draft$/i;
    case "update": return /^update (branch|with merge commit)$/i;
    case "merge": return a.method === "squash" ? /^(squash and merge|confirm squash and merge)$/i : a.method === "rebase" ? /^(rebase and merge|confirm rebase and merge)$/i : /^(merge pull request|create a merge commit|confirm merge)$/i;
    case "ci": return /^approve and run( workflows)?$/i;
  }
}

/** Pure: whether the page's state shows an action done: the item's state label (Open, Closed, Merged, Draft) after it. */
export function stateShows(a: TeamAction, state: string | null): boolean | null {
  const s = (state ?? "").toLowerCase();
  if (!s) return null;
  switch (a.op) {
    case "close": return s.includes("closed");
    case "reopen": return s.includes("open") && !s.includes("draft");
    case "merge": return s.includes("merged");
    case "draft": return s.includes("draft");
    case "ready": return s.includes("open") && !s.includes("draft");
    default: return null;
  }
}

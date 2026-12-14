// Team notes in GitHub's timeline: the team bucket's notes and suggestions of the item (background/team.ts), drawn
// like comments with a Team chip next to Home's entries (timeline.ts places both), and the note box above GitHub's
// comment form. Every note and reply goes to the team bucket: the box names the bucket and says it is visible to the
// whole team; there is no audience choice. Without a team bucket the box is a prompt to connect one. When Home holds
// the same bucket for the page's workspace, the box writes through Home (`note.write`), so the agents that wrote about
// the item hear of it; otherwise the worker uploads it as this person. Writes need a trusted click and run in the
// worker, which checks the page, the item and the GitHub login; nothing here posts to GitHub. A suggestion's public text
// enters GitHub's DOM only on Insert, into GitHub's own box, and the person posts it with GitHub's button.

import type { ExtContext } from "@/gen/ExtContext";
import type { ExtSuggestion } from "@/gen/ExtSuggestion";
import { request, sentSummary, type TeamAction, type TeamEntry, type TeamItemView, type TeamPublic, type TeamState } from "../../shared/messages";
import { actionWords, controlLabels, insertText, plan, resultLink, sameText, stateShows, type Step } from "../../team/assist";
import { findAnchor } from "./anchors";
import { elapsed, type ItemPage } from "./item";
import { observeSubmit, write } from "./insert";
import { markdown } from "./markdown";
import { button, h, logo, more, mount, unmount } from "./widgets";

const BOX = "note-box";
const ago = (at: number) => { const e = elapsed(at); return e === "now" ? "now" : `${e} ago`; };
const fail = (e: unknown) => (e instanceof Error ? e.message : String(e));
const keyOf = (p: { repo: string; number: number }) => `${p.repo.toLowerCase()}#${p.number}`;
export const author = (by: { github: string; agent?: string }) => (by.agent ? `${by.agent} for ${by.github}` : by.github);

let team: TeamState | null = null;
const views = new Map<string, TeamItemView>();
const loadErrors = new Map<string, string>();
const loading = new Set<string>();
/** The note being typed per page, the record it answers, and the last answer of the box. */
const drafts = new Map<string, string>();
const replying = new Map<string, string>();
let status: { key: string; text: string; error: boolean } | null = null;
let busy = false;
let rerender: () => void = () => undefined;

/** The login github.com shows signed in (GitHub's own meta tag); the worker refuses writes for another account. */
export const pageLogin = () => document.querySelector<HTMLMetaElement>('meta[name="user-login"]')?.content?.trim() || null;
const kindOf = (page: ItemPage): "pr" | "issue" => (page.kind === "issue" ? "issue" : "pr");

export function setTeam(next: TeamState | null, onChange: () => void) {
  rerender = onChange;
  const was = team;
  team = next;
  if (!next || next.bucket !== was?.bucket || next.repos.join() !== was?.repos.join()) { views.clear(); loadErrors.clear(); }
}

export const teamOn = () => !!team;

/** Reads the item's team notes through the worker (it keeps them 60 s; `fresh` reads the bucket again). */
export function loadTeam(page: { repo: string; number: number; url: string }, fresh = false) {
  if (!team || team.status === "reconnect") return;
  const key = keyOf(page);
  if (loading.has(key)) return;
  loading.add(key);
  void request("team.item", { url: page.url, fresh })
    .then((v) => { if (v) views.set(key, v); else views.delete(key); loadErrors.delete(key); })
    .catch((e) => loadErrors.set(key, fail(e)))
    .finally(() => { loading.delete(key); rerender(); });
}

export function clearTeam() {
  views.clear();
  loadErrors.clear();
  unmount(BOX);
}

/** The team entries of the page, for the timeline (an item outside the bucket's repositories has none). */
export function teamEntries(page: ItemPage): TeamEntry[] {
  return team ? views.get(keyOf(page))?.entries ?? [] : [];
}

/** What changes a team entry's drawing (the timeline's re-render key). */
export function teamFingerprint(e: TeamEntry, page: ItemPage) {
  const hd = heads.get(keyOf(page));
  return [e.id, e.unread, e.pending, e.revised_by, e.results.length, replying.get(e.id), notes.get(e.id)?.text, hd?.sha, hd?.at, headLoading.has(keyOf(page))];
}

const allowed = (page: ItemPage) => !!team && team.repos.includes(page.repo.toLowerCase());
const homeBucket = (ctx: ExtContext | null) => ctx?.team?.bucket ?? null;

/** One team entry: an avatar letter, a header (author · Team · what · age), the note or the suggestion. */
export function teamEntry(root: ShadowRoot, page: ItemPage, e: TeamEntry, link: (id: string, label: string) => HTMLElement, onReply: (id: string) => void, home: ExtSuggestion | null = null): HTMLElement {
  const view = views.get(keyOf(page));
  const byId = (id: string | null) => (id ? view?.entries.find((x) => x.id === id) ?? null : null);
  const what = e.type === "note" ? (e.reply_to ? "reply" : "note") : e.public ? `suggests a ${e.public.kind}` : "suggests an action";
  const head = h("div", { class: "lp-tl-head" }, h("span", { class: "lp-grow" }, h("strong", { text: author(e.by) }), " ", h("span", { class: "lp-tag", text: "Team", title: `In the team bucket ${view?.bucket ?? ""}: visible to the whole team` }), h("span", { class: "lp-muted", text: ` · ${what} · ${ago(e.at)}` })));
  if (e.unread) head.append(h("span", { class: "lp-new", text: "New", title: "You have not marked this seen yet" }));
  if (e.pending) head.append(h("span", { class: "lp-tag lp-need", text: "Waiting", title: "It refers to a record that is not in the bucket yet" }));
  const to = byId(e.reply_to ?? e.note_id);
  if (to) head.append(link(to.id, `answers ${author(to.by)}'s ${to.type === "note" ? "note" : "suggestion"}`));
  head.append(more(root, e.type === "note" ? "Team note" : "Team suggestion", () => [
    { label: "Reply", hint: "A team note that answers this one", onSelect: () => onReply(e.id) },
    { label: "Copy link", hint: "Its link: put it in a note to point at this one", onSelect: () => void navigator.clipboard.writeText(`https://github.com/${page.repo}/issues/${page.number}#lp-note-${e.id}`).catch(() => undefined) },
  ]));
  const body = h("div", { class: "lp-tl-body" });
  if (e.text) body.append(e.type === "note" ? markdown(e.text, { here: { repo: page.repo, number: page.number } }) : h("div", { class: "lp-muted" }, markdown(e.text, { here: { repo: page.repo, number: page.number } })));
  const card = h("div", { class: "lp-tl-box" }, head);
  if (body.childNodes.length) card.append(body);
  if (e.type === "suggest") card.append(suggestionBlock(root, page, e, byId, link, home));
  const avatar = h("div", { class: "lp-tl-avatar", attrs: { "aria-hidden": "true" } }, (e.by.github[0] ?? "?").toUpperCase());
  return h("div", { class: "lp-tl" }, avatar, card);
}

/** Pull request heads read this tab (null: GitHub did not answer), kept 60 s; a head check is about now. */
const heads = new Map<string, { sha: string | null; at: number }>();
const headLoading = new Set<string>();
function headOf(page: ItemPage): string | null | undefined {
  if (page.kind === "issue") return undefined;
  const key = keyOf(page);
  const h0 = heads.get(key);
  if ((!h0 || Date.now() - h0.at > 60_000) && !headLoading.has(key)) {
    headLoading.add(key);
    void request("team.head", { url: page.url }).catch(() => null)
      .then((sha) => { heads.set(key, { sha: sha ?? null, at: Date.now() }); })
      .finally(() => { headLoading.delete(key); rerender(); });
  }
  return h0 ? h0.sha : undefined;
}

/** Per suggestion: what the person is doing on GitHub (a form being watched) and the last answer. */
const assisting = new Map<string, { stop: () => void; step: Step }>();
const notes = new Map<string, { text: string; error: boolean }>();
const say = (id: string, text: string, error = false) => { notes.set(id, { text, error }); rerender(); };

/** GitHub's comments by `login` shown on the page since `after`, newest first: their permalink and rendered text. */
function postedBy(login: string, after: number, prefixes: string[]): { link: string; text: string }[] {
  const found: { link: string; text: string; at: number }[] = [];
  const seen = new Set<string>();
  for (const a of Array.from(document.querySelectorAll<HTMLAnchorElement>("a[href*='#']"))) {
    const hash = (a.getAttribute("href") ?? "").split("#")[1] ?? "";
    if (!prefixes.some((p) => hash.startsWith(p)) || seen.has(hash)) continue;
    const box = a.closest(".timeline-comment, .review-comment, .js-comment, .TimelineItem, [data-testid*='comment' i], [id^='issuecomment-'], [id^='pullrequestreview-'], [id^='discussion_r']");
    if (!box) continue;
    // The author's name, or the last part of its profile link (an avatar link has no text).
    const by = box.querySelector(".author, a[data-hovercard-type='user'], [data-testid='avatar-link']");
    const who = (by?.textContent?.trim() || (by?.getAttribute("href") ?? "").split("/").filter(Boolean).at(-1) || "").replace(/^@/, "");
    if (who.toLowerCase() !== login.toLowerCase()) continue;
    const when = Date.parse(box.querySelector("relative-time[datetime], time[datetime]")?.getAttribute("datetime") ?? "");
    if (Number.isFinite(when) && when < after - 120_000) continue;
    seen.add(hash);
    const base = location.pathname.replace(/\/files$/, "").replace(/\/$/, "");
    found.push({ link: `https://github.com${base}#${hash}`, text: box.querySelector(".comment-body, .markdown-body")?.textContent ?? box.textContent ?? "", at: Number.isFinite(when) ? when : 0 });
  }
  return found.sort((x, y) => y.at - x.at);
}

/** The item's state label as GitHub shows it (Open, Closed, Merged, Draft). */
const stateText = () => document.querySelector("[data-testid='header-state'], .gh-header-meta .State, span.State, .State")?.textContent?.trim() ?? null;

/** Records a step's result: the worker uploads a `result` record signed by this person (kept to retry when it fails). */
function record(page: ItemPage, e: TeamEntry, step: Step, link: string) {
  void request("team.result", { url: page.url, kind: kindOf(page), suggestion: e.id, step, link, login: pageLogin() })
    .then((v) => { views.set(keyOf(page), v); say(e.id, "Result shared with the team."); })
    .catch((x) => { say(e.id, `Result not synced: ${fail(x)}. Retry it from the note box above GitHub's comment form (it sends the same record).`, true); loadTeam(page, true); });
}

/** After GitHub's form was submitted: looks for the posted comment (this login, after the suggestion, its text) for up
 * to a minute, then records it; when the page does not show it, the person pastes its link. */
function verifyPosted(page: ItemPage, e: TeamEntry, body: string, prefixes: string[]) {
  const login = pageLogin();
  if (!login) { say(e.id, "Signed out of GitHub: sign in, then use Record result.", true); return; }
  say(e.id, "Checking GitHub for the posted text…");
  const started = Date.now();
  const tick = () => {
    const hit = postedBy(login, e.at, prefixes).find((c) => sameText(c.text, body));
    if (hit) { record(page, e, "public", hit.link); return; }
    if (Date.now() - started > 60_000) { say(e.id, "The posted text is not on this page yet: reload it, or use Record result… with the link of your comment.", true); return; }
    setTimeout(tick, 2000);
  };
  setTimeout(tick, 1500);
}

/** GitHub's own controls for an action, scrolled to and focused: never clicked. */
function showControl(a: TeamAction): boolean {
  const re = controlLabels(a);
  const el = Array.from(document.querySelectorAll<HTMLElement>("button, summary, [role='button'], a.btn, input[type='submit']"))
    .find((b) => re.test((b.textContent || (b as HTMLInputElement).value || b.getAttribute("aria-label") || "").trim()) && b.offsetParent !== null);
  if (!el) return false;
  el.scrollIntoView({ block: "center" });
  el.focus({ preventScroll: true });
  return true;
}

/** Insert a suggested comment into GitHub's field (a review thread's reply box, else the conversation's comment box). */
function insertComment(page: ItemPage, e: TeamEntry, p: Extract<TeamPublic, { kind: "comment" }>) {
  const params = { repo: page.repo, number: page.number, comment: p.replyTo ?? "" };
  let box: Element | null = null;
  if (p.replyTo?.startsWith("discussion_r")) {
    box = findAnchor("thread-reply", params)?.el ?? null;
    if (!(box instanceof HTMLTextAreaElement)) {
      const opener = findAnchor("thread-reply-opener", params)?.el;
      if (opener instanceof HTMLElement) { opener.scrollIntoView({ block: "center" }); opener.focus(); say(e.id, "Open the thread's reply box (GitHub's Reply button, now focused), then Insert again."); return; }
    }
  } else box = findAnchor("comment-box", params)?.el ?? null;
  if (!(box instanceof HTMLTextAreaElement)) { say(e.id, "GitHub's comment box is not on the page.", true); return; }
  if (box.value.trim() && !window.confirm("GitHub's box already has text. Add the suggested comment below it?")) return;
  box.scrollIntoView({ block: "center" });
  write(box, insertText(page.repo, page.number, p), "append");
  assisting.get(e.id)?.stop();
  const stop = observeSubmit(box, (posted) => { assisting.delete(e.id); verifyPosted(page, e, p.body.trim() ? p.body : posted, ["issuecomment-", "discussion_r"]); });
  assisting.set(e.id, { stop, step: "public" });
  say(e.id, "Inserted: edit it if you like and post it with GitHub's button. The extension then checks it on GitHub and shares the result.");
}

/** The paste fallback: the link of what the person did, checked to be this item's. */
function recordByLink(page: ItemPage, e: TeamEntry, step: Step) {
  const base = `https://github.com/${page.repo}/${page.kind === "issue" ? "issues" : "pull"}/${page.number}`;
  const raw = window.prompt(step === "public" ? "Link of the comment or review you posted on GitHub (Copy link on it):" : `Link of ${page.repo}#${page.number} after you did it on GitHub:`, step === "public" ? "" : base);
  if (!raw) return;
  const link = resultLink(raw, page.repo, page.number);
  if (!link) { say(e.id, `Not a link of ${page.repo}#${page.number}.`, true); return; }
  record(page, e, step, link);
}

function suggestionBlock(root: ShadowRoot, page: ItemPage, e: TeamEntry, byId: (id: string | null) => TeamEntry | null, link: (id: string, label: string) => HTMLElement, home: ExtSuggestion | null): HTMLElement {
  const issue = page.kind === "issue";
  const wrap = h("div", { class: "lp-sugg" });
  const p = e.public;
  const title = !p ? "Suggested action" : p.kind === "comment" ? (p.replyTo ? "Suggested reply" : "Suggested comment") : p.event === "APPROVE" ? "Suggested approving review" : p.event === "REQUEST_CHANGES" ? "Suggested review requesting changes" : "Suggested review";
  wrap.append(h("div", { class: "lp-row" }, logo(), h("span", { class: "lp-title", text: title }), h("span", { class: "lp-muted lp-grow", text: e.head ? ` · for commit ${e.head.slice(0, 7)}` : "" })));
  if (p) wrap.append(h("div", { class: "lp-sugg-text" }, p.body.trim() ? markdown(p.body, { here: { repo: page.repo, number: page.number } }) : h("span", { class: "lp-muted", text: "No summary." })));
  if (p?.kind === "review") for (const l of p.lines) wrap.append(h("div", { class: "lp-sugg-text" }, h("strong", { text: `${l.path}:${l.startLine && l.startLine !== l.line ? `${l.startLine}–` : ""}${l.line}${l.side === "LEFT" ? " (removed)" : ""}` }), markdown(l.body)));
  if (e.actions.length) wrap.append(h("div", { class: "lp-sugg-text lp-muted", text: `${p ? "Then" : "Do"}: ${e.actions.map((a) => actionWords(a, issue)).join(", ")}. With GitHub's own controls.` }));
  for (const r of e.results) wrap.append(h("div", { class: "lp-row lp-muted" }, h("span", { class: "lp-grow", text: `Done on GitHub by ${r.by} · ${r.step === "public" ? "the text" : "the action"} · ${ago(r.at)}` }), h("a", { class: "lp-plain", text: "View", attrs: { href: r.url } })));
  if (e.revised_by.length) {
    const line = h("div", { class: "lp-refs lp-muted" }, "Revised in ");
    e.revised_by.forEach((id, i) => { const r = byId(id); line.append(i ? ", " : "", link(id, r ? `${author(r.by)}'s newer suggestion` : "a newer suggestion")); });
    wrap.append(line);
  }
  // Posted by hand from Home's Insert: Home writes no result, so the team entry offers its steps to record one.
  if (home && home.status !== "posted_by_hand") {
    // This person's own Home holds it: Home posts it (or did) and writes the result; nothing to do here but sync.
    wrap.append(h("div", { class: "lp-muted", text: `Handled from your Launchpad Home (${home.status.replace(/_/g, " ")}).` }));
    if (home.team_unsynced) wrap.append(h("div", { class: "lp-row lp-error" }, h("span", { class: "lp-grow", text: "Result not synced to the team bucket." }), button("Sync result", () => void request("suggestion.team-sync", { id: home.id }).then(() => { notes.delete(e.id); loadTeam(page, true); }).catch((x) => say(e.id, `Result not synced: ${fail(x)}`, true)), { small: true, title: "Sends the same result record again" })));
    const n = notes.get(e.id);
    if (n) wrap.append(h("div", { class: n.error ? "lp-error" : "lp-muted", text: n.text, attrs: { role: "status" } }));
    return wrap;
  }
  if (e.pending || e.revised_by.length) return wrap;
  const pl = plan(e, issue, e.head && !issue ? headOf(page) : null);
  if (!pl.steps.length) return wrap;
  const now = heads.get(keyOf(page))?.sha;
  if (pl.state === "stale") {
    wrap.append(h("div", { class: "lp-error", text: `The pull request moved since this suggestion (written for ${e.head!.slice(0, 7)}, now ${now?.slice(0, 7) ?? "?"}): it is out of date, so its steps are off. Ask for a new one.` }));
    return wrap;
  }
  if (pl.state === "unchecked" && e.head) wrap.append(h("div", { class: "lp-muted", text: headLoading.has(keyOf(page)) ? "Checking the pull request's head…" : `The pull request's head could not be read: check that its last commit is ${e.head.slice(0, 7)} before you act.` }));
  const actions = h("div", { class: "lp-actions" });
  const step = pl.steps[0]!;
  if (step.step === "public" && p?.kind === "comment") {
    actions.append(button(p.replyTo?.startsWith("discussion_r") ? "Insert into thread reply" : "Insert into comment box", () => insertComment(page, e, p), { small: true, title: "Puts the text into GitHub's box; you edit it and post it with GitHub's button" }));
  } else if (step.step === "public" && p?.kind === "review") {
    if (page.kind !== "pr_files") actions.append(button("Open Files changed", () => { location.href = `https://github.com/${page.repo}/pull/${page.number}/files`; }, { small: true, title: "Its line comments show on their lines there, to insert one by one" }));
    actions.append(button("Copy summary", () => void navigator.clipboard.writeText(p.body).then(() => say(e.id, `Copied: paste it into GitHub's Review changes form and choose ${p.event === "APPROVE" ? "Approve" : p.event === "REQUEST_CHANGES" ? "Request changes" : "Comment"}.`)).catch(() => undefined), { small: true }));
    actions.append(button("I submitted it", () => {
      const login = pageLogin();
      const hit = login ? postedBy(login, e.at, ["pullrequestreview-"]).find((c) => !p.body.trim() || sameText(c.text, p.body)) : null;
      if (hit) record(page, e, "public", hit.link);
      else say(e.id, "Your review is not on this page: open the Conversation tab after submitting it, or use Record result… with its link.", true);
    }, { small: true, title: "Checks that your review is on GitHub, then shares the result" }));
  } else if (step.step === "action:0") {
    const a = e.actions[0]!;
    actions.append(button("Show GitHub's control", () => { if (!showControl(a)) say(e.id, `GitHub's control to ${actionWords(a, issue)} is not on this page (maybe a permission or a merge box further down).`, true); }, { small: true, title: "Scrolls to GitHub's own button and focuses it; you click it" }));
    actions.append(button("I did it", () => {
      const shows = stateShows(a, stateText());
      if (shows === false) { say(e.id, "The page does not show it yet: reload after GitHub's change.", true); return; }
      if (shows === null && !window.confirm(`Record that you did "${actionWords(a, issue)}" on GitHub? The page cannot show it.`)) return;
      record(page, e, "action:0", `https://github.com/${page.repo}/${issue ? "issues" : "pull"}/${page.number}`);
    }, { small: true, title: "Checks the page, then shares the result with the team" }));
  }
  wrap.append(h("div", { class: "lp-muted", text: `Next: ${step.what}.` }));
  actions.append(more(root, "Team suggestion", () => [{ label: "Record result…", hint: "Paste the link of what you did on GitHub", onSelect: () => recordByLink(page, e, step.step) }]));
  wrap.append(actions);
  const n = notes.get(e.id);
  if (n) wrap.append(h("div", { class: n.error ? "lp-error" : "lp-muted", text: n.text, attrs: { role: "status" } }));
  return wrap;
}

/** Team suggested reviews of a pull request still to post, in Home's shape for Files changed (ids `team:<record id>`,
 * no attribution, nothing recorded on Home): not revised, not posted yet, not out of date, and not one this person's
 * Home holds (Home draws its own). */
export function teamReviews(page: ItemPage, homeIds: Set<string>): ExtSuggestion[] {
  const out: ExtSuggestion[] = [];
  for (const e of teamEntries(page)) {
    const p = e.public;
    if (e.type !== "suggest" || p?.kind !== "review" || e.pending || e.revised_by.length || homeIds.has(e.id) || e.results.some((r) => r.step === "public")) continue;
    if (plan(e, false, e.head ? headOf(page) : null).state === "stale") continue;
    out.push({
      team_id: e.id, team_unsynced: false, merge: null, run_ci: false, close: false, actions: [], headline: "Suggested review", id: `team:${e.id}`, kind: "review", number: page.number, head: e.head, comments: p.lines.length, status: "draft", session_id: null,
      bot: `${author(e.by)} (Team)`, reply_to: null, text: p.body, attribution: "", event: p.event, created_at: e.at, author: author(e.by), body: p.body,
      lines: p.lines.map((l) => ({ part: `line:${l.path}:${l.line}:${l.side}`, path: l.path, line: l.line, start_line: l.startLine ?? null, side: l.side, body: l.body, state: null })),
    });
  }
  return out;
}
export const isTeamId = (id: string) => id.startsWith("team:");

/** The note box above GitHub's comment form: the team composer, or a prompt to connect a team bucket. */
export function renderNoteBox(page: ItemPage, ctx: ExtContext | null, ws: string | null, form: Element): HTMLElement | null {
  const key = keyOf(page);
  const view = views.get(key) ?? null;
  // Home's setup of this bucket that is not finished refuses writes: this person's notes then go straight to the bucket.
  const homePending = !!team && homeBucket(ctx) === team.bucket && !!ctx?.team?.pending;
  const viaHome = !!team && !!ws && homeBucket(ctx) === team.bucket && !homePending;
  const target = replying.get(key) ?? null;
  const last = status?.key === key ? status : null;
  const unread = view?.entries.filter((e) => e.unread) ?? [];
  const fingerprint = JSON.stringify([page.url, homePending, team?.bucket, team?.status, team?.repos, !!view, view?.fetched_at, view?.unsent, target, last, busy, viaHome, loadErrors.get(key), unread.length]);
  // Neither a team bucket nor Home's context: nothing on the page (an extension that is not connected draws nothing).
  if (!team && !ctx) { unmount(BOX); return null; }
  const w = mount(BOX, fingerprint, form, "beforebegin", "card");
  if (!w.fresh) return w.host;
  const card = h("div", { class: "lp-card lp-notebox" });
  w.root.append(card);
  if (!team) {
    card.append(h("div", { class: "lp-row" }, logo(), h("span", { class: "lp-title", text: "Team notes" })), h("div", { class: "lp-muted", text: "Connect a team bucket to write notes here: open the Launchpad panel (toolbar button) → Settings → Team notes. Notes there are visible to your whole team." }));
    return w.host;
  }
  const header = h("div", { class: "lp-row" }, logo(), h("span", { class: "lp-title", text: "Team note" }), h("span", { class: "lp-muted lp-grow", text: ` · ${team.bucket} · Visible to the whole team` }));
  card.append(header);
  if (homePending) card.append(h("div", { class: "lp-error", text: "Home's setup of this bucket is not finished: Home refuses its agents' team notes and suggestions until it is (Launchpad panel → Settings → Team notes)." }));
  if (!allowed(page)) { card.append(h("div", { class: "lp-muted", text: `${page.repo} is not in the team bucket's repositories: add it in the Launchpad panel → Settings → Team notes.` })); return w.host; }
  if (team.status === "reconnect") { card.append(h("div", { class: "lp-error", text: `Reconnect bucket in the Launchpad panel: ${team.error ?? "a permission is missing"}. Notes cannot be sent meanwhile.` })); return w.host; }
  const err = loadErrors.get(key);
  if (err && !view) { card.append(h("div", { class: "lp-error", text: `Team notes did not load: ${err}` }), h("div", { class: "lp-actions" }, button("Try again", () => loadTeam(page, true), { small: true }))); return w.host; }
  if (!view) { card.append(h("div", { class: "lp-muted", text: "Loading team notes…" })); return w.host; }
  if (target) {
    const to = view.entries.find((e) => e.id === target);
    card.append(h("div", { class: "lp-row lp-muted" }, h("span", { class: "lp-grow", text: `Replying to ${to ? `${author(to.by)}'s ${to.type === "note" ? "note" : "suggestion"}` : "a note"}` }), button("Cancel", () => { replying.delete(key); rerender(); }, { small: true })));
  }
  const area = h("textarea", { attrs: { "aria-label": "Team note", placeholder: "A note for your team about this item (Markdown). Everyone who can read the team bucket sees it." } });
  area.value = drafts.get(key) ?? "";
  for (const type of ["keydown", "keypress", "keyup"] as const) area.addEventListener(type, (ev) => ev.stopPropagation());
  area.addEventListener("input", () => drafts.set(key, area.value));
  const add = h("button", { class: "lp-btn lp-primary lp-small", text: busy ? "Sending…" : target ? "Add reply" : "Add team note", attrs: { type: "button", title: `Saves it to ${team.bucket}: visible to the whole team. Ctrl+Enter adds it too.` } });
  add.disabled = busy;
  const send = (ev: Event) => {
    ev.preventDefault();
    ev.stopPropagation();
    // Only the person's own click or key writes (never an event the page synthesized).
    if (!ev.isTrusted || busy || !area.value.trim()) return;
    busy = true;
    status = null;
    rerender();
    const done = (text: string, error = false) => { busy = false; status = { key, text, error }; rerender(); };
    const body = area.value;
    const p = viaHome
      ? request("note.write", { repo: page.repo, number: page.number, body, workspace: ws, reply_to: target }).then((r) => { loadTeam(page, true); return sentSummary(r, `Saved to ${team!.bucket}.`).text; })
      : request("team.publish", { url: page.url, kind: kindOf(page), text: body, reply_to: target, login: pageLogin() }).then((v) => { views.set(key, v); return `Saved to ${team!.bucket}.`; });
    p.then((text) => { drafts.delete(key); replying.delete(key); done(text); }).catch((x) => { const why = fail(x); done(/^not sent/i.test(why) ? why : `Not sent: ${why}`, true); });
  };
  add.addEventListener("click", send);
  area.addEventListener("keydown", (ev) => { if (ev.key === "Enter" && (ev.ctrlKey || ev.metaKey) && !ev.isComposing) send(ev); });
  const row = h("div", { class: "lp-actions" }, add);
  if (unread.length) {
    const seen = button(`Mark ${unread.length} seen`, () => {
      void request("team.ack", { url: page.url, kind: kindOf(page), ids: unread.map((e) => e.id), login: pageLogin() })
        .then((v) => { views.set(key, v); rerender(); })
        .catch((x) => { status = { key, text: `Not marked: ${fail(x)}`, error: true }; rerender(); });
    }, { small: true, title: "Tells the team you saw these notes (it assigns nothing)" });
    row.append(seen);
  }
  row.append(h("button", { class: "lp-btn lp-small", text: "Refresh", attrs: { type: "button", title: "Read the team bucket again" }, on: { click: () => loadTeam(page, true) } }));
  if (last) row.append(h("span", { class: last.error ? "lp-error lp-grow" : "lp-muted lp-grow", text: last.text, attrs: { role: "status", style: "margin-top: 0" } }));
  card.append(area, row);
  for (const u of view.unsent) {
    card.append(h("div", { class: "lp-row lp-error" },
      h("span", { class: "lp-grow", text: `Not sent (${u.type}): ${u.excerpt.slice(0, 80)}${u.excerpt.length > 80 ? "…" : ""} · ${u.error}` }),
      button("Retry", () => void request("team.retry", { path: u.path }).then(() => loadTeam(page, true)).catch((x) => { status = { key, text: fail(x), error: true }; loadTeam(page, true); }), { small: true, title: "Sends the same record again" }),
      button("Discard", () => void request("team.discard", { path: u.path }).then(() => loadTeam(page, true)), { small: true })));
  }
  if (view.warnings.length) card.append(h("div", { class: "lp-muted", text: `${view.warnings.length} team ${view.warnings.length === 1 ? "record needs" : "records need"} a look: ${[...new Set(view.warnings.map((x) => x.message))].slice(0, 3).join("; ")}.` }));
  return w.host;
}

/** Reply from an entry's menu: the box answers that record. */
export function replyTo(page: ItemPage, id: string) {
  replying.set(keyOf(page), id);
  rerender();
}

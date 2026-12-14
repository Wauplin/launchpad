// Team notes in GitHub's timeline: the team bucket's notes and suggestions of the item (background/team.ts), drawn
// like comments with a Team chip next to Home's entries (timeline.ts places both), and the note box above GitHub's
// comment form. Every note and reply goes to the team bucket: the box names the bucket and says it is visible to the
// whole team; there is no audience choice. Without a team bucket the box is a prompt to connect one. When Home holds
// the same bucket for the page's workspace, the box writes through Home (`note.write`), so the agents that wrote about
// the item hear of it; otherwise the worker uploads it as this person. Writes need a trusted click and run in the
// worker, which checks the page, the item and the GitHub login; nothing here posts to GitHub. A suggestion's public text
// enters GitHub's DOM only on Insert, into GitHub's own box, and the person posts it with GitHub's button.

import type { ExtContext } from "@/gen/ExtContext";
import { request, sentSummary, type TeamAction, type TeamEntry, type TeamItemView, type TeamState } from "../../shared/messages";
import { findAnchor } from "./anchors";
import { elapsed, type ItemPage } from "./item";
import { write } from "./insert";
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
export function loadTeam(page: ItemPage, fresh = false) {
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
export function teamFingerprint(e: TeamEntry) {
  return [e.id, e.unread, e.pending, e.revised_by, e.results.length, replying.get(e.id)];
}

const allowed = (page: ItemPage) => !!team && team.repos.includes(page.repo.toLowerCase());
const homeBucket = (ctx: ExtContext | null) => ctx?.team?.bucket ?? null;

/** Pure: an action of a suggestion in words. */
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

/** One team entry: an avatar letter, a header (author · Team · what · age), the note or the suggestion. */
export function teamEntry(root: ShadowRoot, page: ItemPage, e: TeamEntry, link: (id: string, label: string) => HTMLElement, onReply: (id: string) => void): HTMLElement {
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
  if (e.type === "suggest") card.append(suggestionBlock(page, e, byId, link));
  const avatar = h("div", { class: "lp-tl-avatar", attrs: { "aria-hidden": "true" } }, (e.by.github[0] ?? "?").toUpperCase());
  return h("div", { class: "lp-tl" }, avatar, card);
}

function suggestionBlock(page: ItemPage, e: TeamEntry, byId: (id: string | null) => TeamEntry | null, link: (id: string, label: string) => HTMLElement): HTMLElement {
  const issue = page.kind === "issue";
  const wrap = h("div", { class: "lp-sugg" });
  const p = e.public;
  const title = !p ? "Suggested action" : p.kind === "comment" ? (p.replyTo ? "Suggested reply" : "Suggested comment") : p.event === "APPROVE" ? "Suggested approving review" : p.event === "REQUEST_CHANGES" ? "Suggested review requesting changes" : "Suggested review";
  wrap.append(h("div", { class: "lp-row" }, logo(), h("span", { class: "lp-title", text: title }), h("span", { class: "lp-muted lp-grow", text: e.head ? ` · for commit ${e.head.slice(0, 7)}` : "" })));
  if (p) wrap.append(h("div", { class: "lp-sugg-text" }, p.body.trim() ? markdown(p.body, { here: { repo: page.repo, number: page.number } }) : h("span", { class: "lp-muted", text: "No summary." })));
  if (p?.kind === "review") for (const l of p.lines) wrap.append(h("div", { class: "lp-sugg-text" }, h("strong", { text: `${l.path}:${l.startLine && l.startLine !== l.line ? `${l.startLine}–` : ""}${l.line}${l.side === "LEFT" ? " (removed)" : ""}` }), markdown(l.body)));
  if (e.actions.length) wrap.append(h("div", { class: "lp-sugg-text lp-muted", text: `${p ? "Then" : "Do"}: ${e.actions.map((a) => actionWords(a, issue)).join(", ")}. Use GitHub's own controls for it.` }));
  for (const r of e.results) wrap.append(h("div", { class: "lp-row lp-muted" }, h("span", { class: "lp-grow", text: `Done on GitHub by ${r.by} · ${r.step === "public" ? "the text" : "the action"} · ${ago(r.at)}` }), h("a", { class: "lp-plain", text: "View", attrs: { href: r.url } })));
  if (e.revised_by.length) {
    const line = h("div", { class: "lp-refs lp-muted" }, "Revised in ");
    e.revised_by.forEach((id, i) => { const r = byId(id); line.append(i ? ", " : "", link(id, r ? `${author(r.by)}'s newer suggestion` : "a newer suggestion")); });
    wrap.append(line);
  }
  if (e.pending) return wrap;
  const actions = h("div", { class: "lp-actions" });
  if (p?.kind === "comment") {
    actions.append(button("Insert into comment box", () => {
      const box = findAnchor("comment-box", { repo: page.repo, number: page.number })?.el;
      if (!(box instanceof HTMLTextAreaElement)) { window.alert("GitHub's comment box is not on the page"); return; }
      if (box.value.trim() && !window.confirm("GitHub's box already has text. Add the suggested comment below it?")) return;
      write(box, p.body, "append");
    }, { small: true, title: "Puts the text into GitHub's box; you edit it and post it with GitHub's button" }));
  } else if (p?.kind === "review") {
    actions.append(button("Copy review summary", () => void navigator.clipboard.writeText(p.body).catch(() => undefined), { small: true, title: "Paste it into GitHub's Review changes form; line comments go on their lines in Files changed" }));
  }
  const step: "public" | "action:0" = p && !e.results.some((r) => r.step === "public") ? "public" : "action:0";
  if (!(step === "action:0" && (!e.actions.length || e.results.some((r) => r.step === "action:0")))) {
    actions.append(button("Mark done…", () => markDone(page, e, step), { small: true, title: "After you did it on GitHub: share the link with the team" }));
  }
  if (actions.childNodes.length) wrap.append(actions);
  return wrap;
}

/** Records a confirmed GitHub action of a suggestion: the person pastes the permalink GitHub gave them. */
function markDone(page: ItemPage, e: TeamEntry, step: "public" | "action:0") {
  const link = window.prompt(step === "public" ? "Link of the comment or review you posted on GitHub (Copy link on it):" : `Link of ${page.repo}#${page.number} after you did it on GitHub:`, step === "public" ? "" : `https://github.com/${page.repo}/${page.kind === "issue" ? "issues" : "pull"}/${page.number}`);
  if (!link) return;
  void request("team.result", { url: page.url, kind: kindOf(page), suggestion: e.id, step, link, login: pageLogin() })
    .then((v) => { views.set(keyOf(page), v); rerender(); })
    .catch((x) => window.alert(fail(x)));
}

/** The note box above GitHub's comment form: the team composer, or a prompt to connect a team bucket. */
export function renderNoteBox(page: ItemPage, ctx: ExtContext | null, ws: string | null, form: Element): HTMLElement | null {
  const key = keyOf(page);
  const view = views.get(key) ?? null;
  const viaHome = !!team && !!ws && homeBucket(ctx) === team.bucket;
  const target = replying.get(key) ?? null;
  const last = status?.key === key ? status : null;
  const unread = view?.entries.filter((e) => e.unread) ?? [];
  const fingerprint = JSON.stringify([page.url, team?.bucket, team?.status, team?.repos, !!view, view?.fetched_at, view?.unsent, target, last, busy, viaHome, loadErrors.get(key), unread.length]);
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

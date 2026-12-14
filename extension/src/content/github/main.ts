// The GitHub layer's loop (notifications.ts has its own, from row states only): at each navigation, the page kind from the URL, the widgets rendered at once from the last
// context of the same repository (so the badge shows within GitHub's render), then Home's context for this page
// through the worker (cached there 30 s), then the widgets again. Bus changes arrive as the worker's `ext.context`
// topic. Widgets are idempotent: renders only change what changed. Two independent sources feed it: Home (context,
// lists, notifications, agents) and the team bucket (`team.item`, `ext.team`; teamTimeline.ts). The layer runs when
// either is connected; each keeps its own errors and freshness, and losing one never clears the other's widgets.

import type { ExtContext } from "@/gen/ExtContext";
import { CONTEXT_TOPIC, request, subscribe, TEAM_TOPIC, type Phase, type TabCommand } from "../../shared/messages";
import { clearTeam, loadTeam, pageLogin, setTeam, teamOn } from "./teamTimeline";
import { beginPage } from "./anchors";
import { closeAgentView } from "./agentView";
import { renderComments, watch } from "./comments";
import { clearFiles, isFiles, renderFiles } from "./files";
import { insertFromPanel, onInserted, renderInsertBanners } from "./insert";
import { isItem } from "./item";
import { clearLists, listsStale, renderLists } from "./lists";
import { clearNotifications, notificationsStale, renderNotifications } from "./notifications";
import { observePage, watchNavigation } from "./navigation";
import { pageOf, type Page } from "./page";
import { renderRepoBadge } from "./repoBadge";
import { renderRepoStrip } from "./repoStrip";
import { renderSidebarBox } from "./sidebarBox";
import { clearTimeline, renderTimeline, showNote } from "./timeline";
import { closeOverlays, unmount, unmountAll } from "./widgets";

let page: Page = pageOf(location.href);
/** The team bucket, status and repositories last seen: a change reads the page's team notes again. */
let lastTeam: string | null = null;
let context: ExtContext | null = null;
/** The last context of each repository (lowercase `owner/name`): what the next page of it shows until Home answers. */
const byRepo = new Map<string, ExtContext>();
let phase: Phase | null = null;
/** Settings → GitHub: fill GitHub's comment box with the agent's draft on its own (off by default). */
let prefill = false;
let generation = 0;
/** Home's context for this page is on its way: the sidebar box keeps its space meanwhile. */
let loading = false;

/** Connected to Home (the list pages ask for rows only then). */
const connected = () => phase === "online" || phase === "offline" || phase === "starting";

function render() {
  if (page.kind === "notifications") {
    if (connected()) renderNotifications(page, render); else clearNotifications();
    return;
  }
  renderRepoBadge(page, context, refresh);
  renderRepoStrip(page, context, refresh);
  if (connected()) renderLists(page, context, render, refresh); else clearLists();
  const forPage = (p: { repo: string; number: number }) => (context && context.page.number === p.number && context.page.repo?.toLowerCase() === p.repo.toLowerCase() ? context : null);
  if (isFiles(page) && (connected() || teamOn())) renderFiles(page, forPage(page), refresh);
  else clearFiles();
  if (isItem(page)) {
    const ctx = forPage(page);
    // Banners first: a prefill changes the box's main action.
    renderInsertBanners(page, ctx, refresh, prefill);
    if (ctx || (loading && phase !== "signed-out" && phase !== "revoked")) renderSidebarBox(page, ctx, refresh);
    else unmount("sidebar-box");
    renderTimeline(page, ctx, refresh);
    watch(renderComments(page, ctx, refresh), render);
  } else {
    unmount("sidebar-box");
    clearTimeline();
    if (!isFiles(page)) watch([], render);
  }
}

/** After an action of the page (a bot asked, an agent stopped): show it at once, then Home's fresh context. */
function refresh() {
  render();
  void load(true);
}

async function load(fresh = false) {
  const mine = ++generation;
  if (!page.repo) return;
  loading = true;
  try {
    const data = await request("context", { url: page.url, fresh });
    if (mine !== generation) return;
    context = data;
    byRepo.set(page.repo.toLowerCase(), data);
    render();
  } catch {
    // Not connected, or Home did not answer: nothing of Home on the page (the side panel says why); team notes stay.
    if (mine === generation && !context) { unmountAll(); render(); }
  } finally {
    if (mine === generation) loading = false;
  }
}

function navigated() {
  page = pageOf(location.href);
  closeAgentView();
  closeOverlays();
  beginPage(page.kind, page.repo ? { repo: page.repo, number: page.number } : page.kind === "notifications" ? { repo: "", number: null } : null);
  context = page.repo ? byRepo.get(page.repo.toLowerCase()) ?? null : null;
  clearLists();
  if (page.kind === "notifications") { generation++; unmountAll(); clearNotifications(); render(); observePage(render); return; }
  clearNotifications();
  if (!page.repo) { generation++; unmountAll(); return; }
  render();
  observePage(render);
  if (isItem(page) || isFiles(page)) loadTeam(page);
  const login = pageLogin();
  if (login) void request("github.login", { login }).catch(() => undefined);
  // Before the first state (a fresh tab) Home's context loads anyway; without Home, only team notes.
  if (phase !== null && !connected()) return;
  void load();
  // `load` took its generation synchronously: the peek counts only until another navigation or load starts.
  const mine = generation;
  // A fresh tab: the worker's context of another page of this repository, until Home answers for this one.
  if (!context) void request("context.peek", { url: page.url }).then((c) => { if (c && mine === generation && !context) { context = c; render(); } }).catch(() => undefined);
}

/** The script starts while GitHub's HTML still loads (`document_start`): Home's context loads meanwhile, and the
 * widgets are tried every 50 ms until the page is parsed, then follow the scoped observer. */
function whileLoading() {
  if (document.readyState !== "loading") return;
  const timer = setInterval(render, 50);
  document.addEventListener("DOMContentLoaded", () => { clearInterval(timer); render(); observePage(render); }, { once: true });
}

/** The panel's buttons for this tab (TabCommand): the same actions as the page's. */
function commands() {
  chrome.runtime.onMessage.addListener((m: TabCommand, sender, reply: (r: { ok: boolean; error?: string }) => void) => {
    if (sender.id !== chrome.runtime.id || sender.tab) return false;
    if (m?.type === "note") {
      reply(isItem(page) && showNote({ repo: page.repo, number: page.number, id: String(m.id) }) ? { ok: true } : { ok: false, error: "This note is not on the page in this tab" });
      return false;
    }
    if (m?.type !== "insert") return false;
    insertFromPanel(isItem(page) ? page : null, context, String(m.suggestion))
      .then(() => reply({ ok: true }), (e) => reply({ ok: false, error: e instanceof Error ? e.message : String(e) }));
    return true;
  });
}

export function start() {
  commands();
  onInserted(() => render());
  // GitHub's own list checkboxes change no markup on every layout: L4's selection bar follows them here.
  document.addEventListener("change", (e) => { if ((page.kind === "pulls" || page.kind === "issues") && e.target instanceof HTMLInputElement && e.target.type === "checkbox") render(); }, true);
  // GitHub opens its line forms and its Review changes dialog by focusing a field or toggling a <details> (no markup
  // change the observer sees): Files changed renders again then.
  const filesRender = (e: Event) => { if (isFiles(page) && (e.type === "toggle" || e.target instanceof HTMLTextAreaElement)) requestAnimationFrame(render); };
  document.addEventListener("focusin", filesRender, true);
  document.addEventListener("toggle", filesRender, true);
  // Live cards count their minutes.
  setInterval(() => { if (isItem(page) && document.visibilityState === "visible") render(); }, 30_000);
  // Team notes while the page is visible: the worker reads the bucket again once its 60 s are over.
  setInterval(() => { if (isItem(page) && teamOn() && document.visibilityState === "visible") loadTeam(page); }, 60_000);
  document.addEventListener("visibilitychange", () => { if (isItem(page) && teamOn() && document.visibilityState === "visible") loadTeam(page); });
  watchNavigation((sameUrl) => {
    if (sameUrl) { render(); observePage(render); } else navigated();
  });
  subscribe([CONTEXT_TOPIC, TEAM_TOPIC], {
    state: (s) => {
      const was = phase;
      phase = s.phase;
      prefill = s.prefill === true;
      const hadTeam = teamOn();
      const teamWas = JSON.stringify(s.team && [s.team.bucket, s.team.status, s.team.repos]);
      setTeam(s.team, render);
      if (s.team && (!hadTeam || teamWas !== lastTeam) && (isItem(page) || isFiles(page))) loadTeam(page);
      lastTeam = teamWas;
      if (!s.team && hadTeam) { clearTeam(); render(); }
      if (s.phase === "online" && was !== "online") { listsStale(); notificationsStale(); if (page.kind === "notifications") render(); else void load(); }
      if (!s.home || s.phase === "revoked" || s.phase === "signed-out") { context = null; byRepo.clear(); clearLists(); clearNotifications(); closeAgentView(); unmountAll(); render(); }
    },
    event: (e) => {
      if (e.topic === TEAM_TOPIC) {
        const items = (e.payload as { items?: string[] } | null)?.items ?? [];
        if (isItem(page) && (items.includes("*") || items.includes(`${page.repo.toLowerCase()}#${page.number}`))) loadTeam(page);
        return;
      }
      const urls = (e.payload as { urls?: string[] | "*" } | null)?.urls;
      // Rows are not cached by the worker: any change of Home's records asks again.
      listsStale();
      notificationsStale();
      if (page.kind === "pulls" || page.kind === "issues" || page.kind === "notifications") render();
      const here = new URL(page.url);
      here.hash = "";
      if (urls === "*" || (Array.isArray(urls) && urls.includes(here.toString()))) void load();
    },
    resync: () => { listsStale(); notificationsStale(); if (page.kind === "notifications") render(); else void load(true); },
  });
  navigated();
  whileLoading();
}

// Team notes: one private Hugging Face bucket per team, the single destination of this browser's notes and replies
// (protocol/team-notes/v1). Independent of Home: its own sign-in scopes, errors and freshness, and it works without a
// Home. Only the worker talks to the Hub; tokens never reach page code, and nothing of a note or of the sign-in goes
// to github.com. Reads: the item's prefix (`GET /api/buckets/{id}/tree/{prefix}`, every page), then each object not
// cached yet (`/buckets/{id}/resolve/{path}`), at most four at a time, reduced by team/protocol.ts; an item is kept
// 60 s, a manual refresh skips that. Writes: a validated record in canonical form, journaled in the outbox first and
// removed once the upload (Xet, through @huggingface/hub) succeeded; a failure leaves it unsent, with Retry sending
// the same bytes. Never another bucket, never a Home note instead.

import { uploadFile } from "@huggingface/hub";
import { RequestError, TEAM_TOPIC, type ConnectionState, type HomeTeam, type TeamEntry, type TeamInfo, type TeamItemView, type TeamRecent, type TeamRecentEntry, type TeamState, type TeamUnsent } from "../shared/messages";
import { canonical, itemPrefix, newRecord, parsePath, parseRecord, recordPath, reduce, type By, type Item, type RawRecord, type TeamRecord } from "../team/protocol";
import protocolText from "../../../protocol/team-notes/v1/README.md?raw";
import { CREATE_SCOPES, HUB, TEAM_SCOPES, accessToken, grantedScopes, signIn, signOut } from "./hf";
import { current, homeJson, update } from "./home";
import { pushEvent } from "./ports";
import { local, removeLocal, setLocal } from "./store";
import { bucketId, itemOfUrl, newBucketBody, readme, repoList } from "../team/inputs";
import { Cache, partition } from "../team/cache";
import { idbStore } from "./idb";

/** A check of the bucket's access is fresh this long; a write after it checks again. */
const CHECK_MS = 5 * 60_000;
const ITEM_TTL_MS = 60_000;
const BODY_TTL_MS = 7 * 86_400_000;
const cache = new Cache(idbStore());
const LOGIN = /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})$/;

// State.

let generation = 0;
type Problem = Pick<TeamState, "status" | "missing" | "error" | "checked_at">;
let problem: Problem = { status: "checking", missing: [], error: null, checked_at: null };

async function config(): Promise<TeamInfo | null> {
  return (await local("team")) ?? null;
}

async function publishState() {
  const team = await config();
  const unsent = (await local("team.outbox"))?.length ?? 0;
  update({ team: team ? { ...team, ...problem, unsent } : null, github_login: (await local("github.login")) ?? null });
}

/** Rebuilds the team state when the worker starts (the access check runs at the first use). */
export async function loadTeam() {
  problem = { status: "checking", missing: [], error: null, checked_at: null };
  const team = await config();
  // A check younger than five minutes (kept across worker restarts) is reused: no request at start.
  const kept = team ? await cache.peek<Problem>(accessKey(team), CHECK_MS) : null;
  if (kept) problem = kept;
  await publishState();
  if (team && !kept) void check().catch(() => undefined);
}

const accessKey = (team: TeamInfo) => `${team.hf}|${team.bucket}|v1|access`;

function changed(items: string[]) {
  pushEvent({ bus: 0, seq: 0, topic: TEAM_TOPIC, type: "changed", payload: { items } });
}

// The Hub.

async function bearer(): Promise<string> {
  const t = await accessToken().catch(() => null);
  if (!t) throw new RequestError("Sign in with Hugging Face again to use team notes", 401);
  return t;
}

const segments = (path: string) => path.split("/").map(encodeURIComponent).join("/");

async function hub(path: string, init: RequestInit = {}): Promise<Response> {
  return fetch(`${HUB}${path}`, { ...init, headers: { ...(init.headers as Record<string, string>), Authorization: `Bearer ${await bearer()}` }, cache: "no-store" });
}

/** Read and write access of the signed-in account to `bucket`, and whether it is private. Reads the bucket's info and
 * asks for its Xet write token (no change to the bucket). */
async function access(bucket: string): Promise<{ missing: ("read" | "write")[]; private: boolean | null; exists: boolean }> {
  const info = await hub(`/api/buckets/${segments(bucket)}`);
  if (info.status === 404) return { missing: ["read", "write"], private: null, exists: false };
  if (!info.ok) return { missing: ["read", "write"], private: null, exists: true };
  const data = await info.json().catch(() => ({}));
  const write = await hub(`/api/buckets/${segments(bucket)}/xet-write-token`);
  return { missing: write.ok ? [] : ["write"], private: data?.private === true, exists: true };
}

/** Checks the connected bucket again; marks it to reconnect (with what is missing) when a permission is gone. */
async function check(): Promise<Problem> {
  const team = await config();
  if (!team) throw new RequestError("No team bucket is connected");
  const mine = generation;
  try {
    const scopes = await grantedScopes();
    const a = await access(team.bucket);
    if (mine !== generation) return problem;
    const missing = [...new Set([...a.missing, ...(scopes.length && !scopes.includes("write-repos") ? ["write" as const] : [])])];
    problem = missing.length || a.private === false
      ? { status: "reconnect", missing, checked_at: Date.now(), error: a.private === false ? `${team.bucket} is public: team notes need a private bucket` : !a.exists ? `${team.bucket} does not exist or this account cannot see it` : `This account lacks ${missing.join(" and ")} access to ${team.bucket}` }
      : { status: "ok", missing: [], error: null, checked_at: Date.now() };
  } catch (e) {
    problem = { status: "reconnect", missing: [], checked_at: Date.now(), error: e instanceof Error ? e.message : String(e) };
  }
  if (problem.status === "ok") await cache.put(accessKey(team), problem);
  else await cache.clear(`${team.hf}|${team.bucket}|`);
  await publishState();
  return problem;
}

/** The connected bucket, checked within five minutes; refuses when a permission is missing. */
async function ready(): Promise<TeamInfo> {
  const team = await config();
  if (!team) throw new RequestError("No team bucket is connected: connect one in the Launchpad panel");
  if (problem.status !== "ok" || !problem.checked_at || Date.now() - problem.checked_at > CHECK_MS) {
    const kept = await cache.peek<Problem>(accessKey(team), CHECK_MS);
    if (kept?.status === "ok") problem = kept; else await check();
  }
  if (problem.status !== "ok") throw new RequestError(`Team bucket ${team.bucket}: ${problem.error ?? "reconnect it"}. Reconnect bucket in the Launchpad panel.`, 403);
  return team;
}

async function put(bucket: string, path: string, text: string) {
  await uploadFile({ repo: { type: "bucket", name: bucket }, accessToken: await bearer(), file: { path, content: new Blob([text], { type: "application/json" }) } });
}

// Connecting.

/** Connects an existing bucket or creates a new private one, then keeps it only when read and write both check out. A
 * person who can only read cannot finish. */
export async function connect(args: { bucket: string; repos: string[]; github: string; create: boolean }): Promise<ConnectionState> {
  const bucket = bucketId(args.bucket);
  const repos = repoList(args.repos);
  const github = args.github.trim();
  if (!LOGIN.test(github)) throw new RequestError("Enter your GitHub login (the account you use on github.com)");
  const me = await signIn(args.create ? CREATE_SCOPES : TEAM_SCOPES);
  if (args.create) {
    const [namespace, name] = bucket.split("/");
    const created = await hub(`/api/buckets/${segments(namespace!)}/${segments(name!)}`, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(newBucketBody()) });
    if (created.status === 409) throw new RequestError(`${bucket} already exists: connect it instead`);
    if (!created.ok) throw new RequestError(`Hugging Face refused to create ${bucket} (${created.status}): check that you may create buckets in ${namespace}`);
  }
  const a = await access(bucket);
  if (!a.exists) throw new RequestError(`${bucket} does not exist or this account cannot see it`);
  if (a.missing.length) throw new RequestError(`This account (${me.name}) lacks ${a.missing.join(" and ")} access to ${bucket}: a team bucket needs both`);
  if (a.private !== true) throw new RequestError(`${bucket} is public: team notes need a private bucket`);
  if (args.create) {
    await put(bucket, "README.md", readme(bucket));
    await put(bucket, "PROTOCOL.md", protocolText);
  }
  generation++;
  clearCaches();
  await setLocal({ team: { bucket, repos, hf: me.name, github, connected_at: Date.now() } });
  problem = { status: "ok", missing: [], error: null, checked_at: Date.now() };
  await publishState();
  changed(["*"]);
  return current();
}

/** Reconnect bucket: asks Hugging Face again for read and write, then checks the bucket. */
export async function reconnect(): Promise<ConnectionState> {
  const team = await config();
  if (!team) throw new RequestError("No team bucket is connected");
  const me = await signIn(TEAM_SCOPES);
  if (me.name !== team.hf) throw new RequestError(`Signed in as ${me.name}, but the team bucket was connected as ${team.hf}: disconnect it first to use another account`);
  await check();
  changed(["*"]);
  return current();
}

/** Disconnect bucket: forgets the bucket, its caches and its unsent records; signs out of Hugging Face only when no Home
 * uses the sign-in. */
export async function disconnect(): Promise<ConnectionState> {
  generation++;
  clearCaches();
  await removeLocal("team", "team.outbox", "team.known", "team.seen");
  if (!current().home) { await signOut(); update({ user: null, phase: "signed-out" }); }
  await publishState();
  changed(["*"]);
  return current();
}

export async function setRepos(repos: string[]): Promise<ConnectionState> {
  const team = await config();
  if (!team) throw new RequestError("No team bucket is connected");
  await setLocal({ team: { ...team, repos: repoList(repos) } });
  clearCaches();
  await publishState();
  void check().catch(() => undefined);
  changed(["*"]);
  return current();
}

// Home.

export async function homeTeam(workspace: string): Promise<HomeTeam | null> {
  const data = await homeJson<HomeTeam | null>(`/api/team?${new URLSearchParams({ workspace })}`);
  return data && typeof data === "object" && "bucket" in data ? data : null;
}

/** Registers the team bucket with Home for a workspace (Home checks it with its own Hugging Face login). */
export async function setHomeTeam(workspace: string): Promise<HomeTeam> {
  const team = await config();
  if (!team) throw new RequestError("Connect a team bucket first");
  return homeJson<HomeTeam>("/api/team", { method: "POST", body: { workspace, bucket: team.bucket, repos: team.repos } });
}

// Reading.

type Listed = { path: string; uploadedAt: string | null; hash: string | null };
function clearCaches() {
  void cache.clear();
}

const itemKey = (team: TeamInfo, repo: string, number: number) => `${partition(team.hf, team.bucket, repo)}#${number}`;
const recentKey = (team: TeamInfo) => `${team.hf}|${team.bucket}|v1|recent`;

/** Every object under `prefix`, following every page of the listing (never inferring absence from a partial page). */
async function list(bucket: string, prefix: string, maxPages = 50): Promise<{ files: Listed[]; complete: boolean }> {
  let url: string | null = `${HUB}/api/buckets/${segments(bucket)}/tree/${segments(prefix.replace(/\/$/, ""))}?recursive=true`;
  const files: Listed[] = [];
  for (let page = 0; url && page < maxPages; page++) {
    const response: Response = await fetch(url, { headers: { Authorization: `Bearer ${await bearer()}` }, cache: "no-store" });
    if (response.status === 404) return { files, complete: true };
    if (response.status === 401 || response.status === 403) { void cache.clear(); void check(); throw new RequestError(`The team bucket refused to list (${response.status}): Reconnect bucket in the Launchpad panel`, response.status); }
    if (!response.ok) throw new RequestError(`The team bucket did not answer (${response.status})`, response.status);
    const data = await response.json() as { type: string; path: string; uploadedAt?: string; mtime?: string; xetHash?: string }[];
    for (const e of data) if (e.type === "file") files.push({ path: e.path, uploadedAt: e.uploadedAt ?? e.mtime ?? null, hash: e.xetHash ?? null });
    const next: string | undefined = response.headers.get("Link")?.match(/<([^>]+)>;\s*rel="next"/)?.[1];
    url = next && next.startsWith(`${HUB}/`) ? next : null;
  }
  return { files, complete: !url };
}

async function body(bucket: string, f: Listed): Promise<string> {
  const key = `body|${bucket}|${f.path}`;
  const known = await cache.peek<{ hash: string | null; text: string }>(key, BODY_TTL_MS);
  if (known && f.hash && known.hash === f.hash) return known.text;
  // The Hub answers with a redirect to its CDN: the browser drops Authorization on a cross-origin redirect.
  const response = await fetch(`${HUB}/buckets/${segments(bucket)}/resolve/${segments(f.path)}`, { headers: { Authorization: `Bearer ${await bearer()}` }, cache: "no-store" });
  if (!response.ok) throw new RequestError(`Could not read ${f.path} (${response.status})`, response.status);
  const text = await response.text();
  if (f.hash) await cache.put(key, { hash: f.hash, text });
  return text;
}

/** Runs `f` on each value, at most four at a time. */
async function pool<T, R>(values: T[], f: (v: T) => Promise<R>): Promise<R[]> {
  const out: R[] = new Array(values.length);
  let next = 0;
  await Promise.all(Array.from({ length: Math.min(4, values.length) }, async () => { while (next < values.length) { const i = next++; out[i] = await f(values[i]!); } }));
  return out;
}

/** Pure: a reduced entry as the GitHub layer draws it. */
export function toEntry(e: ReturnType<typeof reduce>["entries"][number], me: { hf: string }, seen: Set<string>): TeamEntry {
  const r = e.record;
  const mine = r.by.hf === me.hf && !r.by.agent;
  return {
    source: "team",
    id: r.id,
    type: r.type,
    at: Date.parse(r.at),
    by: r.by,
    text: r.type === "note" ? r.data.text : r.data.teamContext ?? null,
    reply_to: r.type === "note" ? r.data.replyTo ?? null : null,
    note_id: r.type === "suggest" ? r.data.noteId ?? null : null,
    supersedes: r.type === "suggest" ? r.data.supersedes ?? null : null,
    head: r.data.head ?? null,
    public: r.type === "suggest" ? r.data.public ?? null : null,
    actions: r.type === "suggest" ? r.data.actions : [],
    revised_by: e.revisedBy,
    results: e.results.map((x) => ({ step: x.data.step, url: x.data.url, by: x.by.github, at: Date.parse(x.at) })),
    pending: e.pending,
    mine,
    unread: !mine && !seen.has(r.id),
  };
}

async function unsentOf(repo: string, number: number): Promise<TeamUnsent[]> {
  return ((await local("team.outbox")) ?? []).filter((u) => u.repo.toLowerCase() === repo.toLowerCase() && u.number === number).map(({ text, ...u }) => ({ ...u, excerpt: text.length > 0 ? excerptOf(text) : "" }));
}

function excerptOf(recordText: string) {
  try {
    const r = JSON.parse(recordText) as TeamRecord;
    const t = r.type === "note" ? r.data.text : r.type === "suggest" ? r.data.public?.body ?? r.data.teamContext ?? "" : r.type;
    return t.slice(0, 200);
  } catch { return ""; }
}

async function readItem(team: TeamInfo, repo: string, number: number): Promise<TeamItemView> {
  const mine = generation;
  const prefix = itemPrefix(repo, number);
  const { files, complete } = await list(team.bucket, prefix);
  if (!complete) throw new RequestError("The team bucket listing of this item did not finish: try again");
  const raw: RawRecord[] = await pool(files.filter((f) => f.path.endsWith(".json") && parsePath(f.path)), async (f) => ({ path: f.path, text: await body(team.bucket, f), uploadedAt: f.uploadedAt, hash: f.hash }));
  if (mine !== generation) throw new RequestError("The team bucket changed meanwhile");
  const known = (await local("team.known")) ?? {};
  const previous = Object.fromEntries(Object.entries(known).filter(([p]) => p.startsWith(`${team.bucket}:${prefix}`)).map(([p, h]) => [p.slice(team.bucket.length + 1), h]));
  const state = reduce(raw, { repo, number }, previous);
  // Remember what was read (bounded): the next read warns about a changed or vanished record.
  const next = { ...known };
  for (const f of files) if (f.hash) next[`${team.bucket}:${f.path}`] = f.hash;
  const keys = Object.keys(next);
  if (keys.length > 5000) for (const k of keys.slice(0, keys.length - 5000)) delete next[k];
  await setLocal({ "team.known": next });
  const seen = new Set([...(state.seen[team.hf] ?? []), ...((await local("team.seen")) ?? [])]);
  return { bucket: team.bucket, repo, number, me: { hf: team.hf, github: team.github }, entries: state.entries.map((e) => toEntry(e, team, seen)), warnings: state.warnings, unsent: await unsentOf(repo, number), fetched_at: Date.now() };
}

/** The team notes of an item page; null without a team bucket or for a repository outside its list. Concurrent tabs
 * share one read. */
export async function item(url: string, fresh = false): Promise<TeamItemView | null> {
  const team = await config();
  const it = itemOfUrl(url);
  if (!team || !it || !team.repos.includes(it.repo.toLowerCase())) return null;
  await ready();
  const mine = generation;
  const view = await cache.get(itemKey(team, it.repo, it.number), ITEM_TTL_MS, fresh, () => readItem(team, it.repo, it.number), () => mine === generation);
  return { ...view, unsent: await unsentOf(it.repo, it.number) };
}

/** The newest notes and suggestions of the allowed repositories (one listing of `v1/items/`, bounded), with whether
 * this person saw them (their acknowledgments in the bucket). */
export async function recentNotes(fresh = false): Promise<TeamRecent> {
  const team = await ready();
  const mine = generation;
  return cache.get(recentKey(team), ITEM_TTL_MS, fresh, () => readRecent(team), () => mine === generation);
}

async function readRecent(team: TeamInfo): Promise<TeamRecent> {
  const { files, complete } = await list(team.bucket, "v1/items/", 20);
  const parsed = files.map((f) => ({ f, p: parsePath(f.path) })).filter((x): x is { f: Listed; p: NonNullable<ReturnType<typeof parsePath>> } => !!x.p && team.repos.includes(`${x.p.owner}/${x.p.repo}`));
  const time = (f: Listed) => (f.uploadedAt ? Date.parse(f.uploadedAt) : 0);
  const shown = parsed.filter((x) => x.p.type === "note" || x.p.type === "suggest").sort((a, b) => time(b.f) - time(a.f)).slice(0, 40);
  const acks = parsed.filter((x) => x.p.type === "ack" && x.p.hf === team.hf).slice(-200);
  const seen = new Set<string>((await local("team.seen")) ?? []);
  await pool(acks, async (x) => { try { const r = JSON.parse(await body(team.bucket, x.f)) as TeamRecord; if (r.type === "ack" && r.by.hf === team.hf && !r.by.agent) r.data.ids.forEach((i) => seen.add(i)); } catch { /* an unreadable ack counts nothing */ } });
  const entries: TeamRecentEntry[] = [];
  await pool(shown, async (x) => {
    try {
      const text = await body(team.bucket, x.f);
      const r = parseRecord(text, x.f.path);
      if (r.type !== "note" && r.type !== "suggest") return;
      const mineRecord = r.by.hf === team.hf && !r.by.agent;
      entries.push({ repo: r.item.repo, number: r.item.number, id: r.id, type: r.type, at: Date.parse(r.at), by: r.by, excerpt: excerptOf(text), unread: !mineRecord && !seen.has(r.id), url: `https://github.com/${r.item.repo}/${r.item.kind === "pr" ? "pull" : "issues"}/${r.item.number}#lp-note-${r.id}` });
    } catch { /* invalid records show on their item's page with a warning */ }
  });
  entries.sort((a, b) => b.at - a.at);
  return { entries, unread: entries.filter((e) => e.unread).length, complete, fetched_at: Date.now() };
}

// Writing.

/** The sender's page must be the item it writes about, signed in on github.com as the person checked at setup. */
function writer(team: TeamInfo, url: string, login: string | null, sender: chrome.runtime.MessageSender, kind: "pr" | "issue"): { by: By; item: Item } {
  const it = itemOfUrl(url);
  const from = sender.tab?.url ? itemOfUrl(sender.tab.url) : null;
  if (!it || (sender.tab && (!from || from.repo.toLowerCase() !== it.repo.toLowerCase() || from.number !== it.number))) throw new RequestError("Team notes are written from their item's page");
  if (!team.repos.includes(it.repo.toLowerCase())) throw new RequestError(`${it.repo} is not in the team bucket's repositories: add it in the Launchpad panel's Settings`);
  if (!login) throw new RequestError(`Sign in to github.com as ${team.github} to write team notes`);
  if (login.toLowerCase() !== team.github.toLowerCase()) throw new RequestError(`github.com is signed in as ${login}, but team notes are set up for ${team.github}`);
  return { by: { hf: team.hf, github: team.github }, item: { repo: it.repo, number: it.number, kind } };
}

async function send(team: TeamInfo, record: TeamRecord) {
  const path = recordPath(record);
  const text = canonical(record);
  const outbox = (await local("team.outbox")) ?? [];
  await setLocal({ "team.outbox": [...outbox, { path, text, type: record.type, repo: record.item.repo, number: record.item.number, error: "Sending…", at: Date.now() }] });
  await publishState();
  await deliver(team, path);
}

/** Uploads one journaled record; on failure it stays unsent with the error. */
async function deliver(team: TeamInfo, path: string) {
  const entry = ((await local("team.outbox")) ?? []).find((u) => u.path === path);
  if (!entry) throw new RequestError("This record is not waiting to be sent");
  try {
    await put(team.bucket, entry.path, entry.text);
  } catch (e) {
    const error = e instanceof Error ? e.message : String(e);
    await setLocal({ "team.outbox": ((await local("team.outbox")) ?? []).map((u) => (u.path === path ? { ...u, error } : u)) });
    await publishState();
    changed([`${entry.repo.toLowerCase()}#${entry.number}`]);
    throw new RequestError(`Not sent to ${team.bucket}: ${error}`);
  }
  await setLocal({ "team.outbox": ((await local("team.outbox")) ?? []).filter((u) => u.path !== path) });
  await cache.drop(itemKey(team, entry.repo, entry.number));
  await cache.drop(recentKey(team));
  await publishState();
  changed([`${entry.repo.toLowerCase()}#${entry.number}`]);
}

async function fresh(url: string): Promise<TeamItemView> {
  const view = await item(url, true);
  if (!view) throw new RequestError("This item has no team notes");
  return view;
}

export async function publish(args: { url: string; kind: "pr" | "issue"; text: string; reply_to?: string | null; login: string | null }, sender: chrome.runtime.MessageSender): Promise<TeamItemView> {
  const team = await ready();
  const { by, item: it } = writer(team, args.url, args.login, sender, args.kind);
  const text = String(args.text ?? "");
  if (!text.trim()) throw new RequestError("Write the note first");
  const record = newRecord("note", by, it, { text, ...(args.reply_to ? { replyTo: String(args.reply_to) } : {}) });
  await send(team, record);
  return fresh(args.url);
}

export async function acknowledge(args: { url: string; kind: "pr" | "issue"; ids: string[]; login: string | null }, sender: chrome.runtime.MessageSender): Promise<TeamItemView> {
  const team = await ready();
  const { by, item: it } = writer(team, args.url, args.login, sender, args.kind);
  const ids = [...new Set((Array.isArray(args.ids) ? args.ids : []).map(String))].slice(0, 100);
  if (!ids.length) throw new RequestError("Nothing to mark seen");
  await setLocal({ "team.seen": [...new Set([...((await local("team.seen")) ?? []), ...ids])].slice(-2000) });
  await send(team, newRecord("ack", by, it, { ids }));
  return fresh(args.url);
}

export async function result(args: { url: string; kind: "pr" | "issue"; suggestion: string; step: "public" | "action:0"; link: string; login: string | null }, sender: chrome.runtime.MessageSender): Promise<TeamItemView> {
  const team = await ready();
  const { by, item: it } = writer(team, args.url, args.login, sender, args.kind);
  await send(team, newRecord("result", by, it, { suggestion: String(args.suggestion), step: args.step === "action:0" ? "action:0" : "public", url: String(args.link).trim() }));
  return fresh(args.url);
}

/** The head commit of a pull request of the allowed repositories, from GitHub's public REST API: no token and no
 * cookie are sent (null when GitHub does not answer it, such as for a private repository). Never cached: a head check
 * is about now. */
export async function head(url: string): Promise<string | null> {
  const team = await config();
  const it = itemOfUrl(url);
  if (!team || !it || it.kind !== "pr" || !team.repos.includes(it.repo.toLowerCase())) return null;
  try {
    const r = await fetch(`https://api.github.com/repos/${it.repo}/pulls/${it.number}`, { headers: { Accept: "application/vnd.github+json" }, credentials: "omit", cache: "no-store" });
    if (!r.ok) return null;
    const sha = (await r.json() as { head?: { sha?: unknown } }).head?.sha;
    return typeof sha === "string" && /^[0-9a-f]{40}$/.test(sha) ? sha : null;
  } catch { return null; }
}

export async function retry(path: string) {
  await deliver(await ready(), String(path));
}

export async function discard(path: string) {
  const outbox = (await local("team.outbox")) ?? [];
  const entry = outbox.find((u) => u.path === path);
  await setLocal({ "team.outbox": outbox.filter((u) => u.path !== path) });
  await publishState();
  if (entry) changed([`${entry.repo.toLowerCase()}#${entry.number}`]);
}

export async function sawLogin(login: string) {
  if (typeof login !== "string" || !LOGIN.test(login) || login === (await local("github.login"))) return;
  await setLocal({ "github.login": login });
  await publishState();
}

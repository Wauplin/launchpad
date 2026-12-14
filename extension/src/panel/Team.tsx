// Team notes in the panel: the Team tab (the newest team notes and suggestions of the allowed repositories, with a
// search and the unread ones first), the setup screen (connect an existing private bucket or create a new one) and the
// Team notes section of Settings. Everything goes through the worker (background/team.ts); the panel never sees a token.

import { useEffect, useState } from "react";
import { age } from "@/lib/format";
import { Icon } from "../icons";
import { request, subscribe, TEAM_TOPIC, type ConnectionState, type HomeTeam, type TeamRecent } from "../shared/messages";
import type { ActiveTab } from "./tab";

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));
const author = (by: { github: string; agent?: string }) => (by.agent ? `${by.agent} for ${by.github}` : by.github);

function openOnGitHub(url: string, tab: ActiveTab | null): Promise<unknown> {
  return tab && tab.url.startsWith("https://github.com/") ? chrome.tabs.update(tab.id, { url }) : chrome.tabs.create({ url });
}

/** The banner of a team bucket that lost a permission: Reconnect bucket asks Hugging Face again. */
export function ReconnectBanner({ state }: { state: ConnectionState }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const team = state.team;
  if (!team || team.status !== "reconnect") return null;
  const missing = team.missing.length ? `Missing ${team.missing.join(" and ")} access. ` : "";
  return <div className="x-banner x-warn" role="alert" style={{ margin: "0 12px 6px", display: "grid", gap: 6 }}>
    <span><Icon name="warn" size={14} /> Team bucket {team.bucket}: {missing}{team.error ?? ""}</span>
    <div className="x-btns">
      <button className="x-btn x-sm" disabled={busy} onClick={() => { setBusy(true); setError(null); void request("team.reconnect").catch((e) => setError(message(e))).finally(() => setBusy(false)); }}>{busy ? "Reconnecting…" : "Reconnect bucket"}</button>
    </div>
    {error && <span className="x-error">{error}</span>}
  </div>;
}

/** The Team tab. */
export function Team({ state, tab, setup }: { state: ConnectionState; tab: ActiveTab | null; setup: () => void }) {
  const [data, setData] = useState<TeamRecent | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);
  const team = state.team;
  const ok = team?.status === "ok";
  // Reading checks the bucket's access first (a bucket still `checking` gets its check this way).
  const live = !!team && team.status !== "reconnect";

  const load = (fresh = false) => {
    setBusy(true);
    void request("team.recent", { fresh }).then((d) => { setData(d); setError(null); }).catch((e) => setError(message(e))).finally(() => setBusy(false));
  };
  useEffect(() => {
    if (!live) return;
    load();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const off = subscribe([TEAM_TOPIC], { event: () => { clearTimeout(timer); timer = setTimeout(() => load(), 500); } });
    // While the panel is open: a fresh listing every minute (a warm reading inside it makes no request).
    const every = setInterval(() => load(), 60_000);
    return () => { off(); clearTimeout(timer); clearInterval(every); };
  }, [live, team?.bucket]);

  if (!team) return <div className="x-body">
    <p className="x-muted" style={{ margin: "4px 2px" }}>Team notes are shared notes about GitHub issues and pull requests, kept in one private Hugging Face bucket for your team. Every note and reply there is visible to the whole team, and shows inside the item's GitHub timeline.</p>
    <button className="x-btn x-pri" onClick={setup}>Connect a team bucket</button>
  </div>;

  const q = query.trim().toLowerCase();
  const list = (data?.entries ?? []).filter((e) => !q || `${e.repo}#${e.number} ${author(e.by)} ${e.excerpt}`.toLowerCase().includes(q));
  const sorted = [...list.filter((e) => e.unread), ...list.filter((e) => !e.unread)];
  return <div className="x-body" style={{ gap: 2 }}>
    <div className="x-small x-muted" style={{ margin: "0 2px 6px" }}>{team.bucket} · visible to the whole team{team.unsent ? ` · ${team.unsent} not sent` : ""}</div>
    <div className="x-btns" style={{ marginBottom: 6 }}>
      <input className="x-field" style={{ flex: 1 }} type="search" aria-label="Search team notes" placeholder="Search team notes" value={query} onChange={(e) => setQuery(e.target.value)} />
      <button className="x-btn x-sm" disabled={busy || !live} onClick={() => load(true)} title="Read the bucket again">{busy ? "…" : "Refresh"}</button>
    </div>
    {error && <p className="x-error">{error}</p>}
    {!ok && team.status === "checking" && <div className="x-line"><span className="x-spin" />Checking the bucket…</div>}
    {ok && !data && !error && <div className="x-line"><span className="x-spin" />Loading…</div>}
    {data && <div className="x-sect">{data.unread ? `${data.unread} unread` : "Newest"}</div>}
    {sorted.map((e) => <div key={e.id} className="x-task" role="group">
      <button className="x-d x-hit" title="Open on GitHub" onClick={() => void openOnGitHub(e.url, tab).catch((x) => setError(message(x)))}>
        <b>{e.unread ? "● " : ""}{e.repo}#{e.number}</b>
        <small>{author(e.by)} · {e.type === "suggest" ? "suggestion" : "note"} · {age(e.at)}</small>
        <small>{e.excerpt}</small>
      </button>
    </div>)}
    {data && !sorted.length && <p className="x-muted" style={{ margin: "8px 4px" }}>{q ? "No team note matches." : `No team notes yet in ${team.repos.join(", ")}.`}</p>}
    {data && !data.complete && <p className="x-small x-faint" style={{ margin: "6px 4px" }}>The bucket has more records than this list reads: older ones show on their item's page.</p>}
  </div>;
}

/** Connect a team bucket: an existing private one, or a new private one. */
export function TeamSetup({ state, back }: { state: ConnectionState; back: () => void }) {
  const [create, setCreate] = useState(false);
  const [bucket, setBucket] = useState("");
  const [repos, setRepos] = useState("");
  const [github, setGithub] = useState(state.github_login ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // With a Home: Home takes the bucket for the page's workspace too (no choice: a team flow never keeps agents' notes
  // private). Home checks it with its own login; when that fails, Home keeps the setup pending and refuses its agents'
  // notes and suggestions until it is fixed.
  const ws = state.home && state.phase === "online" ? state.workspace : null;
  const wsName = state.workspaces.find((w) => w.id === ws)?.name ?? "this workspace";
  const submit = (event: React.FormEvent) => {
    event.preventDefault();
    setBusy(true); setError(null);
    void (async () => {
      await request("team.connect", { bucket, repos: repos.split(/[\s,]+/), github, create });
      if (ws) {
        try { await request("team.home.set", { workspace: ws }); } catch (e) {
          throw new Error(`The bucket is connected in this browser, but Home could not use it for ${wsName}: ${message(e)} Until it can, Home refuses its agents' notes and suggestions there (none are kept private instead). Fix it, then use Settings → Team notes → Use for Home's agents.`);
        }
      }
      back();
    })().catch((e) => setError(message(e))).finally(() => setBusy(false));
  };
  return <div className="x-app">
    <header className="x-top">
      <button className="x-ib" aria-label="Back" title="Back" onClick={back}><Icon name="back" /></button>
      <span className="x-title">Connect a team bucket</span>
    </header>
    <form className="x-body" onSubmit={submit}>
      <p className="x-muted" style={{ margin: "0 2px" }}>One private Hugging Face bucket per team. Every note and reply saved there is visible to everyone who can read the bucket: manage who that is on Hugging Face.</p>
      <div className="x-sizes" role="radiogroup" aria-label="Bucket">
        <button type="button" role="radio" aria-checked={!create} className={`x-btn x-sm ${!create ? "x-pri" : ""}`} onClick={() => setCreate(false)}>Existing bucket</button>
        <button type="button" role="radio" aria-checked={create} className={`x-btn x-sm ${create ? "x-pri" : ""}`} onClick={() => setCreate(true)}>New private bucket</button>
      </div>
      <label className="x-small x-faint">Bucket (namespace/name)<input className="x-field" style={{ marginTop: 4 }} required placeholder="my-org/team-notes" value={bucket} onChange={(e) => setBucket(e.target.value)} spellCheck={false} autoComplete="off" /></label>
      <label className="x-small x-faint">Repositories (owner/repo, one per line)<textarea className="x-field" style={{ marginTop: 4 }} rows={3} required placeholder="example-org/example-repo" value={repos} onChange={(e) => setRepos(e.target.value)} spellCheck={false} /></label>
      <label className="x-small x-faint">Your GitHub login<input className="x-field" style={{ marginTop: 4 }} required placeholder="octocat" value={github} onChange={(e) => setGithub(e.target.value)} spellCheck={false} autoComplete="off" /></label>
      <small className="x-faint">Hugging Face asks for read and write access together ({create ? "and the right to create a repository, " : ""}write access is not limited to this bucket: it covers what your account can write). Launchpad checks both on this bucket before keeping it; read access alone cannot finish setup. Notes go only to this bucket, and only for these repositories.</small>
      {create && <small className="x-faint">Launchpad creates the bucket as private and adds a short README.md and PROTOCOL.md to it.</small>}
      {ws && <small className="x-faint">Home's agents in {wsName} use it too: their notes and suggestions about these repositories go to this bucket, also while Chrome is closed. Home checks the bucket with its own Hugging Face login.</small>}
      {error && <p className="x-error" role="alert">{error}</p>}
      <button className="x-btn x-pri" type="submit" disabled={busy || !state.client_id}>{busy ? "Connecting…" : create ? "Create and connect" : "Connect"}</button>
      {!state.client_id && <small className="x-muted">Sign in with Hugging Face is not configured: set its client ID in Settings first.</small>}
    </form>
  </div>;
}

/** Settings → Team notes: the bucket, its repositories, Home's use of it, Reconnect and Disconnect. */
export function TeamSettings({ state, setup }: { state: ConnectionState; setup: () => void }) {
  const team = state.team;
  const [repos, setRepos] = useState(team?.repos.join("\n") ?? "");
  const [home, setHome] = useState<HomeTeam | null | undefined>(undefined);
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  const ws = state.workspace;
  const online = !!state.home && state.phase === "online";
  useEffect(() => { setRepos(team?.repos.join("\n") ?? ""); }, [team?.repos.join(",")]);
  useEffect(() => {
    if (!online || !ws) { setHome(undefined); return; }
    void request("team.home.get", { workspace: ws }).then(setHome).catch(() => setHome(undefined));
  }, [online, ws, team?.bucket]);
  const run = (what: string, f: () => Promise<unknown>) => { setBusy(what); setError(null); setSaved(null); void f().catch((e) => setError(message(e))).finally(() => setBusy(null)); };
  const wsName = state.workspaces.find((w) => w.id === ws)?.name ?? "this workspace";

  return <>
    <div className="x-sect" style={{ marginLeft: 4, marginTop: 16 }}>Team notes</div>
    {!team
      ? <div className="x-setrow" style={{ display: "grid", gap: 6 }}>
        <small className="x-muted">No team bucket: notes cannot be written from GitHub. Connect your team's private Hugging Face bucket, or create one.</small>
        <div className="x-btns"><button className="x-btn x-sm" onClick={setup}>Connect a team bucket</button></div>
      </div>
      : <div className="x-setrow" style={{ display: "grid", gap: 6 }}>
        <span className="x-d"><b style={{ fontWeight: 500 }}>{team.bucket}</b><small>As {team.hf} on Hugging Face and {team.github} on GitHub · {team.status === "ok" ? "read and write checked" : team.status === "checking" ? "checking…" : `reconnect: ${team.error ?? "a permission is missing"}`}</small>{team.unsent > 0 && <small>{team.unsent} not sent: retry them on their item's page</small>}</span>
        <label className="x-small x-faint">Repositories (owner/repo, one per line)<textarea className="x-field" style={{ marginTop: 4 }} rows={3} value={repos} onChange={(e) => { setRepos(e.target.value); setSaved(null); }} spellCheck={false} /></label>
        <div className="x-btns">
          <button className="x-btn x-sm" disabled={!!busy} onClick={() => run("repos", async () => { await request("team.repos", { repos: repos.split(/[\s,]+/) }); setSaved("Saved"); })}>Save repositories</button>
          {team.status !== "ok" && <button className="x-btn x-sm" disabled={!!busy} onClick={() => run("reconnect", () => request("team.reconnect"))}>{busy === "reconnect" ? "Reconnecting…" : "Reconnect bucket"}</button>}
          {saved && <span className="x-small x-muted" role="status" style={{ alignSelf: "center" }}>{saved}</span>}
        </div>
        {online && ws && <>
          <small className="x-muted">{home === undefined ? "Checking Home…" : home?.pending ? `Home's setup of ${home.bucket} for ${wsName} is not finished (${home.error ?? "its check failed"}): Home refuses its agents' notes and suggestions there until it is.` : home ? home.bucket === team.bucket ? `Home's agents in ${wsName} write their notes to this bucket too, as ${home.hf_account}, also while Chrome is closed.` : `Home's agents in ${wsName} write to another bucket: ${home.bucket}.` : `Home's agents in ${wsName} still keep their notes on Home only.`}</small>
          {home !== undefined && (home?.bucket !== team.bucket || home.pending) && <div className="x-btns"><button className="x-btn x-sm" disabled={!!busy} onClick={() => run("home", async () => setHome(await request("team.home.set", { workspace: ws })))}>{busy === "home" ? "Checking with Home…" : home?.pending ? "Check again" : `Use for Home's agents in ${wsName}`}</button></div>}
        </>}
        {confirm
          ? <div className="x-btns"><button className="x-btn x-sm x-danger" disabled={!!busy} onClick={() => run("disconnect", async () => { await request("team.disconnect"); setConfirm(false); })}>{team.unsent ? `Disconnect and drop ${team.unsent} unsent` : "Disconnect bucket"}</button><button className="x-btn x-sm" onClick={() => setConfirm(false)}>Cancel</button></div>
          : <div className="x-btns"><button className="x-btn x-sm" onClick={() => setConfirm(true)}>Disconnect bucket</button></div>}
      </div>}
    {error && <p className="x-error" style={{ marginTop: 8 }}>{error}</p>}
  </>;
}

// Connected: the header (workspace, Today's count, Settings) and the tabs: Chat (a bot about the current page, on any
// site), This item (on a GitHub pull request or issue: what Launchpad has about it), Today (the agents' unread notes and
// the workspace's Today items), Team (the team bucket's notes) and Agents (the workspace's agents). With a team bucket
// and no Home, only the Team tab. Everything heavy opens in Launchpad.

import { useEffect, useState } from "react";
import type { ConnectionState } from "../shared/messages";
import { request } from "../shared/messages";
import { Icon } from "../icons";
import { pageOf } from "../content/github/page";
import { Agents } from "./Agents";
import { Chat } from "./Chat";
import { ITEM_KINDS, Item } from "./Item";
import { Today } from "./Today";
import { ReconnectBanner, Team } from "./Team";
import type { Screen } from "./main";
import { useActiveTab } from "./tab";

/** `showToday`: the amber count opens the Today tab. */
export function Header({ state, open, showToday }: { state: ConnectionState; open: (s: Screen) => void; showToday: () => void }) {
  const [error, setError] = useState<string | null>(null);
  const choose = (id: string) => {
    setError(null);
    request("workspace.set", { id }).catch((e) => setError(e instanceof Error ? e.message : String(e)));
  };
  const today = state.today;
  return <>
    <header className="x-top">
      <img className="x-logo" src={chrome.runtime.getURL("icons/48.png")} alt="" />
      <span className="x-title">Launchpad</span>
      {today !== null && today > 0 && <button className="x-count x-today" title={`Today: ${today} waiting for you`} onClick={showToday}>{today}</button>}
      {state.workspaces.length > 0 && <select className="x-ws" aria-label="Workspace" title="The extension's workspace: its Today count shows on the toolbar button" value={state.workspace ?? ""} onChange={(e) => choose(e.target.value)}>
        {state.workspaces.map((w) => <option key={w.id} value={w.id}>{w.name}</option>)}
      </select>}
      <button className="x-ib" aria-label="Settings" title="Settings" onClick={() => open("settings")}><Icon name="gear" /></button>
    </header>
    {error && <p className="x-error" style={{ margin: "0 14px" }}>{error}</p>}
  </>;
}

type Tab = "chat" | "item" | "today" | "agents" | "team";

export function Connected({ state, open }: { state: ConnectionState; open: (s: Screen) => void }) {
  const tab = useActiveTab();
  // A tab whose address the extension may not read has an empty URL.
  const page = tab && /^https?:\/\//.test(tab.url) ? pageOf(tab.url) : null;
  const onItem = !!page && (ITEM_KINDS as readonly string[]).includes(page.kind) && !!page.repo && !!page.number;
  const home = !!state.home;
  const [view, setView] = useState<Tab>(home ? "chat" : "team");
  const [bot, setBot] = useState<string | null>(null);
  // The chat's thread of that bot (null: its most recent thread); This item's Continue opens the item's thread.
  const [thread, setThread] = useState<string | null>(null);
  // Leaving a GitHub item goes back to the chat.
  useEffect(() => { if (!onItem) setView((v) => (v === "item" ? "chat" : v)); }, [onItem]);
  // Without Home only the Team tab has something to show.
  useEffect(() => { if (!home) setView("team"); }, [home]);

  const tabs: [Tab, string][] = home ? [["chat", "Chat"], ...(onItem ? [["item", "This item"] as [Tab, string]] : []), ["today", "Today"], ["team", "Team"], ["agents", "Agents"]] : [["team", "Team"]];
  return <div className="x-app">
    <Header state={state} open={open} showToday={() => setView("today")} />
    {state.phase === "starting" && <div className="x-banner x-off" style={{ margin: "0 12px 6px" }}><span className="x-spin" /><span>Home is starting…</span></div>}
    {state.phase === "offline" && <div className="x-banner x-warn" style={{ margin: "0 12px 6px" }}><Icon name="warn" size={14} /><span>Home does not answer. Trying again…</span></div>}
    {state.phase === "connecting" && <div className="x-banner x-off" style={{ margin: "0 12px 6px" }}><span className="x-spin" /><span>Connecting…</span></div>}
    <ReconnectBanner state={state} />
    <nav className="x-tabs" role="tablist" aria-label="Views">
      {tabs.map(([id, label]) => <button key={id} role="tab" aria-selected={view === id} className={view === id ? "x-on" : ""} onClick={() => setView(id)}>{label}</button>)}
    </nav>
    {view === "item" && onItem && tab && page
      ? <Item state={state} tab={tab} page={page} chatWith={(id, t) => { setBot(id); setThread(t ?? null); setView("chat"); }} />
      : view === "team" ? <Team state={state} tab={tab} setup={() => open("team-setup")} />
      : view === "today" ? <Today state={state} tab={tab} />
      : view === "agents" ? <Agents state={state} />
      : <Chat state={state} tab={tab} botId={bot} setBotId={setBot} threadId={thread} setThreadId={setThread} />}
  </div>;
}

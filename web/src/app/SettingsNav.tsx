// The list of Settings pages while Settings is open (laptop): a second column between the main sidebar and the page,
// like the agent and chat lists, with a search field that finds a page by its name or a keyword.

import { Link } from "@tanstack/react-router";
import { Icon } from "@/components/Icon";
import { useColumn } from "@/components/ResizeHandle";
import { useScope } from "@/lib/workspace";
import { settingsPages, useSettingsSearch, type NavEntry } from "@/features/settings/nav";

export const inSettings = (pathname: string) => pathname === "/settings" || pathname.startsWith("/settings/");

function SettingsLink({ e, detail }: { e: NavEntry; detail?: string }) {
  return (
    <Link to={e.to} activeOptions={{ exact: !!e.exact, includeSearch: false }} className="flex min-h-[30px] flex-none items-center gap-2 rounded-control px-[9px] text-[13px] text-ink-2 no-underline hover:bg-sunk hover:text-ink" activeProps={{ className: "!bg-paper !text-ink font-semibold shadow-[inset_0_0_0_1px_var(--color-line)]", "aria-current": "page" } as never}>
      <Icon name={e.icon} size={14} className="flex-none" />
      <span className="min-w-0 truncate">{e.label}</span>
      {detail && <span className="ml-auto min-w-0 truncate text-[12px] font-normal text-ink-3">{detail}</span>}
    </Link>
  );
}

export function SettingsNav() {
  const workspace = useScope().workspace;
  const query = useSettingsSearch((s) => s.query);
  const setQuery = useSettingsSearch((s) => s.set);
  const pages = settingsPages(query);
  const column = useColumn("settings-nav", "settings list");
  return (
    <>
    <aside className="flex flex-none flex-col bg-chrome" style={{ width: column.width }} aria-label="Settings">
      <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto px-2 pt-2.5 pb-2">
        <div className="flex items-center px-[9px] text-[15px] font-semibold text-ink">Settings</div>
        <label className="flex h-8 flex-none items-center gap-1.5 rounded-control border border-line bg-paper px-2 text-ink-3 focus-within:border-teal">
          <Icon name="search" size={12} />
          <input type="search" size={1} aria-label="Search settings" placeholder="Search settings" className="min-w-0 flex-1 bg-transparent text-[13px] text-ink outline-none" value={query} onChange={(e) => setQuery(e.target.value)} />
        </label>
        <nav className="flex flex-none flex-col gap-3" aria-label="Settings pages">
          {pages.workspace.length > 0 && <div className="flex flex-col gap-px" title="Settings of the workspace shown in this window">
            {pages.workspace.map((e) => <SettingsLink key={e.to} e={e} detail={workspace.name} />)}
          </div>}
          {pages.groups.length > 0 && <div className={`flex flex-col gap-3 ${pages.workspace.length > 0 ? "border-t border-line-2 pt-3" : ""}`}>
            <div className="px-[9px] text-[13px] font-semibold text-ink" title="Shared by every workspace">Launchpad</div>
            {pages.groups.map((g) => (
              <div key={g.group} className="flex flex-col gap-px">
                <div className="seclabel px-[9px] pb-1">{g.group}</div>
                {g.items.map((e) => <SettingsLink key={e.to} e={e} />)}
              </div>
            ))}
          </div>}
          {!pages.workspace.length && !pages.groups.length && <div className="px-[9px] text-[12px] text-ink-3">No settings page matches “{query.trim()}”.</div>}
        </nav>
      </div>
    </aside>
    {column.handle}
    </>
  );
}

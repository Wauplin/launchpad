// Settings → Tools: what agents call with a lent secret. The tool registry (each tool names the token it sends), the
// tokens of Home's vault, MCP servers, and the sessions that hold credentials now. Secrets are write-only.

import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { HomeToken } from "@/gen/HomeToken";
import type { LeaseInfo } from "@/gen/LeaseInfo";
import type { ProxyAuth } from "@/gen/ProxyAuth";
import type { Tool } from "@/gen/Tool";
import type { ToolTest } from "@/gen/ToolTest";
import type { ToolInstallKind } from "@/gen/ToolInstallKind";
import type { VaultOverview } from "@/gen/VaultOverview";
import { toast, toastError } from "@/components/Toast";
import { Badge, ConfirmButton, Empty, ErrorState, Choice, Choices, Loading, MenuSection, RowActions, SettingRow, Token } from "@/components/ui";
import { MenuItem } from "@/components/Popover";
import { Icon } from "@/components/Icon";
import { api } from "@/lib/api";
import { ago } from "@/lib/format";
import { useSessions } from "@/lib/queries";
import { useWorkspaces } from "@/lib/workspace";
import { Card, SettingsPage } from "./SettingsView";
import { McpServers } from "./McpServers";
import { AddSecret, EntryRow, slug, useVault } from "./Vault";

export { useVault } from "./Vault";

export function ToolsView() {
  const vault = useVault();
  const qc = useQueryClient();
  const refresh = () => qc.invalidateQueries({ queryKey: ["vault"] });
  const v = vault.data;
  return (
    <SettingsPage title="Tools" intro="What agents call with a lent secret. Home keeps each token and lends it to each session through its runner's proxy: agents only see placeholders. What an agent may do is decided by each token's scopes. Secrets are never shown again.">
      {vault.isLoading ? <Loading what="tools" /> : vault.error ? <ErrorState error={vault.error} /> : v && <>
        <Tools v={v} onDone={refresh} />
        <Card title="Tokens">
          <span className="text-[12px] text-ink-3">The secrets tools send: each tool names its token by ID.</span>
          {v.entries.filter((e) => e.kind === "token").length === 0 && <Empty icon="info">No token yet. Add the tokens your tools use, for example a fine-grained GitHub token.</Empty>}
          {v.entries.filter((e) => e.kind === "token").map((e) => <EntryRow key={e.id} id={e.id} name={e.name} detail={e.detail} updatedAt={e.updated_at} onDone={refresh} />)}
          <AddSecret label="Add a token" kind="token" hint="A token or API key. Tools reference it by its ID." onDone={refresh} />
        </Card>
      </>}
      <McpServers />
      <Leases />
    </SettingsPage>
  );
}

const AUTH_LABEL: Record<ProxyAuth["kind"], string> = { bearer: "Bearer header", basic: "Basic auth", header: "Custom header", query: "Query parameter" };

function authText(a: ProxyAuth): string {
  switch (a.kind) {
    case "basic": return `basic ${a.user}`;
    case "header": return `header ${a.name}${a.prefix ? ` ${a.prefix}` : ""}`;
    case "query": return `query ${a.param}`;
    default: return "bearer";
  }
}

/** One host rule per line: `<host> bearer`, `<host> basic <user>`, `<host> header <name> [prefix]`, `<host> query <param>`. */
export function parseHosts(text: string): { host: string; auth: ProxyAuth }[] {
  return text.split("\n").map((l) => l.trim()).filter(Boolean).map((line) => {
    const [host, kind = "bearer", a = "", ...rest] = line.split(/\s+/);
    const auth: ProxyAuth = kind === "basic" ? { kind: "basic", user: a || "x-access-token" } : kind === "header" ? { kind: "header", name: a, prefix: rest.join(" ") } : kind === "query" ? { kind: "query", param: a } : { kind: "bearer" };
    return { host, auth };
  });
}

function installText(t: Tool): string {
  const i = t.install;
  if (!i) return "no install";
  return i.kind === "github_release" ? `GitHub release ${i.source} (${i.asset})` : `${i.kind === "url" ? "download" : i.kind} ${i.source}`;
}

/** `KEY=value` per line, the tool's settings (`Tool.vars`). */
export function parseVars(text: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const line of text.split("\n")) {
    const l = line.trim();
    if (!l) continue;
    const at = l.indexOf("=");
    if (at > 0) out[l.slice(0, at).trim()] = l.slice(at + 1).trim();
    else out[l] = "";
  }
  return out;
}

const varsText = (vars: Tool["vars"]) => Object.entries(vars ?? {}).map(([k, v]) => `${k}=${v}`).join("\n");

/** The kept tool that already sends another token to one of `t`'s hosts: a launch gets only the first (by name), like
 * the lease (`vault::host_conflict`). */
export function hostConflict(kept: Tool[], t: Tool): Tool | undefined {
  if (!t.credential) return undefined;
  return kept.find((k) => k.credential && k.credential !== t.credential && k.hosts.some((a) => t.hosts.some((b) => a.host.toLowerCase() === b.host.toLowerCase())));
}

/** A tool row: Edit visible; Test (Home calls the tool's check URL with the token; only the answer comes back) and
 * Delete in ⋯. The test result shows in the row. */
function ToolRow({ t, missing, conflict, wsName, onEdit, onDone }: { t: Tool; missing: boolean; conflict: Tool | undefined; wsName: (id: string) => string; onEdit: () => void; onDone: () => unknown }) {
  const [result, setResult] = useState<ToolTest | null>(null);
  const [busy, setBusy] = useState(false);
  const test = () => { setBusy(true); void api.post<ToolTest>(`/api/vault/tools/${t.id}/test`, {}).then(setResult, toastError).finally(() => setBusy(false)); };
  return (
    <div className="group flex flex-wrap items-center gap-2 text-[13px]">
      <span className="grid min-w-0 flex-1 gap-0.5">
        <span className="flex flex-wrap items-center gap-1.5"><b>{t.name}</b><span className="font-mono text-[12px] text-ink-3">{t.id}</span>{missing && <Badge tone="attn">token {t.credential} missing</Badge>}</span>
        {conflict && <span className="text-[12px] text-ink-3">Uses the same host as {conflict.name}: a launch gets {conflict.name} unless you pick {t.name} in the composer's Tools.</span>}
        <span className="text-[12px] text-ink-3">{installText(t)} · {t.env.join(", ") || "no variable"}{Object.keys(t.vars ?? {}).length > 0 && ` · settings ${Object.entries(t.vars).map(([k, x]) => `${k}=${x}`).join(", ")}`} · {t.hosts.map((h) => h.host).join(", ") || "no host"} · {t.workspaces.length ? t.workspaces.map(wsName).join(", ") : "not granted"}</span>
      </span>
      {busy ? <span className="text-[12px] text-ink-3">Testing…</span> : result && <Badge tone={result.ok ? "ok" : "attn"} title={result.message}>{result.ok ? "token works" : result.status ? `refused · ${result.status}` : "unreachable"}</Badge>}
      <RowActions label={`More actions for ${t.name}`} width={64} main={<button className="btn btn-sm" onClick={onEdit}>Edit</button>} more={(close) => <>
        {t.check_url && <MenuItem icon={<Icon name="check" size={14} />} label="Test" detail="Home calls its check URL with the token" disabled={busy} onClick={() => { close(); test(); }} />}
        <MenuSection><ConfirmButton icon="trash" consequence={`Deletes ${t.name} and its token. New sessions no longer get it.`} confirmLabel="Delete" onConfirm={() => api.delete(`/api/vault/tools/${t.id}`).then(() => { close(); return onDone(); }, toastError)}>Delete</ConfirmButton></MenuSection>
      </>} />
    </div>
  );
}

function Tools({ v, onDone }: { v: VaultOverview; onDone: () => unknown }) {
  // `?tool=<id>` (a tool added from an Ask card) opens its form, to paste the token.
  const asked = new URLSearchParams(location.search).get("tool");
  const [editing, setEditing] = useState<Tool | null>(() => v.tools.find((t) => t.id === asked) ?? null);
  const workspaces = useWorkspaces().data ?? [];
  const wsName = (id: string) => (id === "*" ? "every workspace" : workspaces.find((w) => w.id === id)?.name ?? id);
  const exportToml = () => void api.get<{ toml: string }>("/api/vault/tools.toml").then((r) => navigator.clipboard.writeText(r.toml)).then(() => toast("Copied the tools as TOML"), toastError);
  return (
    <Card title="Tools" end={<button className="btn btn-sm" onClick={exportToml}>Copy as TOML</button>}>
      <span className="text-[12px] text-ink-3">Runners install each granted tool in their own folder, on the agent's PATH. Its variables hold a placeholder; the proxy adds the token on its hosts.</span>
      {v.tools.length === 0 && <Empty icon="term">No tool yet. Start from GitHub CLI or Hugging Face CLI below.</Empty>}
      {v.tools.map((t, i) => <ToolRow key={t.id} t={t} missing={!!t.credential && !v.entries.some((e) => e.id === t.credential)} conflict={hostConflict(v.tools.slice(0, i), t)} wsName={wsName} onEdit={() => setEditing(t)} onDone={onDone} />)}
      {editing ? <ToolEditor tool={editing} v={v} onClose={() => setEditing(null)} onDone={onDone} /> : (
        <div className="flex flex-wrap gap-2">
          {v.templates.filter((t) => !v.tools.some((x) => x.id === t.id)).map((t) => <button key={t.id} className="btn btn-sm" onClick={() => setEditing(t)}>Add {t.name}</button>)}
          <button className="btn btn-sm" onClick={() => setEditing({ id: "", name: "", install: null, credential: null, env: [], hosts: [], workspaces: ["*"], check_url: null, vars: {} })}>Add another tool</button>
        </div>
      )}
    </Card>
  );
}

const HOME_TOKEN_LABEL: Record<HomeToken, string> = { github: "GitHub", huggingface: "Hugging Face" };

/** The short tool form: the API token first, everything else under Advanced (prefilled from the template). */
function ToolEditor({ tool, v, onClose, onDone }: { tool: Tool; v: VaultOverview; onClose: () => void; onDone: () => unknown }) {
  const workspaces = useWorkspaces().data ?? [];
  const custom = !tool.id;
  const help = v.template_help.find((h) => h.id === tool.id);
  const homeToken = help?.home_token && v.home_tokens.includes(help.home_token) ? help.home_token : null;
  const [t, setT] = useState<Tool>(tool);
  const [hosts, setHosts] = useState(tool.hosts.map((h) => `${h.host} ${authText(h.auth)}`).join("\n"));
  const [vars, setVars] = useState(varsText(tool.vars));
  const [token, setToken] = useState("");
  const [useHome, setUseHome] = useState(false);
  const [busy, setBusy] = useState(false);
  const set = (patch: Partial<Tool>) => setT((x) => ({ ...x, ...patch }));
  const id = t.id || slug(t.name);
  const tokens = v.entries.filter((e) => e.kind === "token");
  // A custom tool's token is saved under the tool's ID unless Advanced names another entry.
  const credential = t.credential || (custom && (token.trim() || useHome) ? id : null);
  const stored = tokens.find((e) => e.id === credential);
  const needsToken = !!credential && !stored && !token.trim() && !useHome;
  const save = async () => {
    setBusy(true);
    try {
      if (credential && useHome && homeToken) await api.post(`/api/vault/entries/${credential}/from-home`, { source: homeToken, name: stored?.name ?? t.name });
      else if (credential && token.trim()) await api.put(`/api/vault/entries/${credential}`, { kind: "token", name: stored?.name ?? t.name, value: token });
      const body: Tool = { ...t, id, credential, hosts: parseHosts(hosts), vars: parseVars(vars) };
      await api.put(`/api/vault/tools/${id}`, body);
      toast(`Saved ${t.name}`);
      onClose();
      await onDone();
    } catch (e) {
      toastError(e);
    } finally {
      setBusy(false);
    }
  };
  const all = t.workspaces.includes("*");
  const toggleWs = (w: string) => set({ workspaces: t.workspaces.includes(w) ? t.workspaces.filter((x) => x !== w) : [...t.workspaces.filter((x) => x !== "*"), w] });
  const kinds: [ToolInstallKind | "none", string][] = [["none", "Nothing to install"], ["github_release", "GitHub release"], ["url", "Download URL"], ["cargo", "cargo install"], ["uv", "uv tool install"], ["npm", "npm package"]];
  return (
    <div className="grid gap-2.5 rounded-card border border-line-2 p-3 text-[13px]">
      {custom ? (
        <label className="grid gap-1"><span className="text-ink-2">Name</span><input className="field-input w-[280px] max-w-full" value={t.name} onChange={(e) => set({ name: e.target.value })} placeholder="Linear" autoFocus /></label>
      ) : <div className="text-[13px] font-semibold">{t.name}</div>}
      <div className="grid gap-1">
        <span className="flex flex-wrap items-center gap-2"><span className="text-ink-2">API token</span>{help && <a className="text-[12px] text-teal-ink hover:underline" href={help.token_url} target="_blank" rel="noreferrer">{help.link_label}</a>}</span>
        {help && help.steps.length > 0 && <ol className="m-0 grid list-decimal gap-0.5 pl-4 text-[12px] text-ink-2">{help.steps.map((x) => <li key={x}>{x}</li>)}</ol>}
        {useHome && homeToken ? (
          <div className="grid gap-1.5 rounded-control bg-attn-soft px-2.5 py-2 text-[12px]">
            <span className="text-attn">Agents will act with Home's own {HOME_TOKEN_LABEL[homeToken]} login and its full access. A fine-grained token limited to what agents need is safer.</span>
            <button className="btn btn-sm w-fit" onClick={() => setUseHome(false)}>Paste a token instead</button>
          </div>
        ) : (
          <div className="flex flex-wrap items-center gap-2">
            <input className="field-input w-[360px] max-w-full font-mono text-[12px]" type="password" value={token} onChange={(e) => setToken(e.target.value)} autoComplete="off" placeholder={stored ? "Leave empty to keep the current token" : "Paste the token"} />
            {homeToken && <button className="btn btn-sm" onClick={() => { setUseHome(true); setToken(""); }}>Use Home's {HOME_TOKEN_LABEL[homeToken]} token</button>}
          </div>
        )}
        {stored && <span className="text-[12px] text-ink-3">Saved as {stored.name} ({stored.detail}), updated {ago(stored.updated_at)}.</span>}
        {custom && <span className="text-[12px] text-ink-3">Set the hosts that receive the token and the variables under Advanced.</span>}
      </div>
      <details className="rounded-control border border-line-2 px-3">
        <summary className="cursor-pointer py-2 text-[12px] text-ink-2">Advanced: ID, install, variables, settings, hosts, workspaces</summary>
        <SettingRow label="Name"><input className="field-input" value={t.name} onChange={(e) => set({ name: e.target.value })} /><input className="field-input w-[160px] font-mono text-[12px]" value={id} onChange={(e) => set({ id: slug(e.target.value) })} disabled={!custom} aria-label="ID" /></SettingRow>
        <SettingRow label="Install" hint="Runs on each runner, in its own folder. {arch} becomes amd64 or arm64.">
          <select className="field-input" value={t.install?.kind ?? "none"} onChange={(e) => set({ install: e.target.value === "none" ? null : { kind: e.target.value as ToolInstallKind, source: t.install?.source ?? "", asset: t.install?.asset ?? "" } })}>
            {kinds.map(([k, label]) => <option key={k} value={k}>{label}</option>)}
          </select>
          {t.install && <input className="field-input min-w-[220px] flex-1 font-mono text-[12px]" value={t.install.source} placeholder={t.install.kind === "github_release" ? "owner/repo" : t.install.kind === "url" ? "https://…" : "package"} onChange={(e) => set({ install: { ...t.install!, source: e.target.value.trim() } })} />}
          {t.install?.kind === "github_release" && <input className="field-input min-w-[200px] font-mono text-[12px]" value={t.install.asset} placeholder="tool_*_linux_{arch}.tar.gz" onChange={(e) => set({ install: { ...t.install!, asset: e.target.value.trim() } })} />}
        </SettingRow>
        <SettingRow label="Token ID" hint="The vault entry the proxy adds on the hosts below. Empty: no token.">
          <input className="field-input w-[200px] font-mono text-[12px]" list="vault-token-ids" value={t.credential ?? ""} placeholder={custom ? id || "my-tool" : ""} onChange={(e) => set({ credential: slug(e.target.value) || null })} />
          <datalist id="vault-token-ids">{tokens.map((e) => <option key={e.id} value={e.id}>{e.name}</option>)}</datalist>
        </SettingRow>
        <SettingRow label="Variables" hint="Set to a placeholder in the agent's environment, for example LINEAR_API_KEY."><input className="field-input min-w-[260px] flex-1 font-mono text-[12px]" value={t.env.join(", ")} onChange={(e) => set({ env: e.target.value.split(/[\s,]+/).filter(Boolean) })} /></SettingRow>
        <SettingRow label="Settings" hint="Values that are not secret, one KEY=value per line, for example an endpoint or a read-only switch. They are set only when the tool's commands run, never in the agent's environment. Needs an install.">
          <textarea className="field-input min-h-[52px] min-w-[300px] flex-1 font-mono text-[12px]" value={vars} onChange={(e) => setVars(e.target.value)} spellCheck={false} placeholder="LINEAR_FORMAT=json" aria-label="Settings" />
        </SettingRow>
        <SettingRow label="Hosts" hint={<>One per line: <code className="font-mono">host bearer</code>, <code className="font-mono">host basic user</code>, <code className="font-mono">host header Name [prefix]</code> or <code className="font-mono">host query param</code>. <code className="font-mono">*.example.com</code> covers subdomains.</>}>
          <textarea className="field-input min-h-[70px] min-w-[300px] flex-1 font-mono text-[12px]" value={hosts} onChange={(e) => setHosts(e.target.value)} spellCheck={false} />
          <span className="text-[11px] text-ink-3">{parseHosts(hosts).map((h) => `${h.host}: ${AUTH_LABEL[h.auth.kind]}`).join(" · ")}</span>
        </SettingRow>
        <SettingRow label="Check URL" hint="An https address on one of the hosts that answers with a valid token; Test calls it from Home.">
          <input className="field-input min-w-[300px] flex-1 font-mono text-[12px]" value={t.check_url ?? ""} placeholder="https://api.example.com/me" onChange={(e) => set({ check_url: e.target.value.trim() || null })} />
        </SettingRow>
        <SettingRow label="Granted in" hint="Sessions of these workspaces get the tool and its token.">
          <Choices label="Granted in">
            <Choice active={all} onClick={() => set({ workspaces: all ? [] : ["*"] })}>Every workspace</Choice>
            {workspaces.map((w) => <Choice key={w.id} active={all || t.workspaces.includes(w.id)} onClick={() => toggleWs(w.id)}>{w.name}</Choice>)}
          </Choices>
        </SettingRow>
      </details>
      <div className="flex flex-wrap items-center gap-2">
        <button className="btn btn-sm btn-primary" disabled={busy || !t.name.trim() || !id || needsToken} onClick={() => void save()}>Save on Home</button>
        <button className="btn btn-sm" onClick={onClose}>Cancel</button>
        {needsToken && <span className="text-[12px] text-ink-3">Paste the token first.</span>}
      </div>
    </div>
  );
}

function Leases() {
  const leases = useQuery({ queryKey: ["vault-leases"], queryFn: () => api.get<LeaseInfo[]>("/api/vault/leases"), refetchInterval: 30_000 });
  const sessions = useSessions().data ?? [];
  const active = (leases.data ?? []).filter((l) => !l.revoked_at);
  return (
    <Card title={`In use now · ${active.length}`}>
      {active.length === 0 ? <Empty icon="clock">No session holds credentials now.</Empty> : active.map((l) => <LeaseRow key={l.id} lease={l} title={sessions.find((s) => s.id === l.session_id)?.title ?? l.session_id} />)}
    </Card>
  );
}

/** A session that holds a lease now and the tools it holds (to change them, stop the agent and launch a new one). */
function LeaseRow({ lease, title }: { lease: LeaseInfo; title: string }) {
  return (
    <div className="flex flex-wrap items-center gap-2 text-[13px]">
      <span className="grid min-w-0 flex-1 gap-0.5">
        <span className="truncate font-semibold">{title}</span>
        <span className="flex flex-wrap items-center gap-1">{lease.tools.map((t) => <Token key={t} tone="teal">{t}</Token>)}<span className="text-[12px] text-ink-3">started {ago(lease.created_at)} · renewed {ago(lease.renewed_at)}</span></span>
      </span>
    </div>
  );
}

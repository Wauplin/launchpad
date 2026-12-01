// Home's vault on the Settings pages: harness logins (the Logins card of Profiles, with Home's own sign-in on a
// Space), and the rows and form shared with the Tokens card of Tools. Secrets are write-only: the page never reads them.

import { useEffect, useRef, useState, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { LoginCheck } from "@/gen/LoginCheck";
import type { VaultKind } from "@/gen/VaultKind";
import type { VaultOverview } from "@/gen/VaultOverview";
import { toast, toastError } from "@/components/Toast";
import { Badge, ConfirmButton, ErrorState, Loading, MenuSection, RowActions } from "@/components/ui";
import { api } from "@/lib/api";
import { delegatedAccess } from "@/lib/deployment";
import { homeStatus } from "@/features/setup/summary";
import { ago, time } from "@/lib/format";
import { useStatus } from "@/lib/queries";
import { runAction } from "@/lib/actions";
import { Card } from "./SettingsView";

export const slug = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 60);

export function useVault() {
  return useQuery({ queryKey: ["vault"], queryFn: () => api.get<VaultOverview>("/api/vault"), staleTime: 30_000 });
}

/** Settings → Profiles → Logins: the harness logins of Home's vault, picked by profiles. */
export function LoginsCard() {
  const vault = useVault();
  const qc = useQueryClient();
  const refresh = () => qc.invalidateQueries({ queryKey: ["vault"] });
  const v = vault.data;
  return (
    <Card title="Logins" tour="settings.vault">
      <span className="text-[12px] text-ink-3">Home keeps each login and lends it to the sessions of the profiles that use it, through its runner's proxy: agents only see placeholders. Secrets are never shown again.</span>
      {vault.isLoading ? <Loading what="logins" /> : vault.error ? <ErrorState error={vault.error} /> : v && v.logins.map((l) => {
        const mine = v.entries.filter((e) => e.kind === l.kind);
        return (
          <div key={l.harness} className="grid gap-1.5 border-b border-line-2 pb-2.5 last:border-b-0 last:pb-0">
            <div className="text-[13px] font-semibold">{l.name}</div>
            {mine.length === 0 && <span className="text-[12px] text-ink-3">No login yet: {l.name} sessions cannot start.</span>}
            {mine.map((e, i) => <LoginRow key={e.id} id={e.id} name={e.name} detail={e.detail} harness={l.harness} harnessName={l.name} note={i === 0 ? "default" : undefined} updatedAt={e.updated_at} onDone={refresh} />)}
            {delegatedAccess() && SIGN_IN[l.harness] ? (
              <HomeSignIn tool={SIGN_IN[l.harness]} name={l.name} onDone={refresh}>
                <AddSecret label="Paste a login instead" kind={l.kind} hint={l.how} multiline={l.kind === "codex_login"} onDone={refresh} />
              </HomeSignIn>
            ) : <AddSecret label={`Add a ${l.name} login`} kind={l.kind} hint={l.how} multiline={l.kind === "codex_login"} onDone={refresh} />}
          </div>
        );
      })}
    </Card>
  );
}

/** Harnesses whose sign-in Home's Space gateway runs itself (`/_home/login`, the same as its setup page). */
const SIGN_IN: Record<string, "claude" | "codex"> = { claude: "claude", codex: "codex" };

type GatewayLogin = { tool: string; running: boolean; link: string | null; code: string | null; needs_code: boolean; error: string | null };

async function gateway(path: string, body: Record<string, unknown>): Promise<{ login: GatewayLogin | null }> {
  const { csrf } = (await homeStatus()) as { csrf?: string };
  const r = await fetch(path, { method: "POST", cache: "no-store", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ ...body, csrf }) });
  const j = (await r.json().catch(() => ({}))) as { error?: string; login?: GatewayLogin | null };
  if (!r.ok) throw new Error(j.error || `Home setup answered ${r.status}`);
  return { login: j.login ?? null };
}

/** Signs in on Home itself, like its setup page: Home runs `claude setup-token`, `codex login --device-auth` or
 * `gh auth login --web`, the owner approves in the browser (and pastes Claude's code back). A harness login goes
 * straight into the vault with a profile that uses it, or replaces the login `replace` in place (same ID and name,
 * so its profiles and leases keep it); GitHub's stays Home's own login (sealed in its bucket). `startNow` starts the
 * sign-in at once (Refresh found a refused login). */
export function HomeSignIn({ tool, name, onDone, children, replace, startNow, onCancel }: { tool: "claude" | "codex" | "github"; name: string; onDone: () => unknown; children?: ReactNode; replace?: string; startNow?: boolean; onCancel?: () => void }) {
  const qc = useQueryClient();
  const [open, setOpenState] = useState(!!startNow);
  const setOpen = (o: boolean) => { setOpenState(o); if (!o) onCancel?.(); };
  const [label, setLabel] = useState("");
  const [login, setLogin] = useState<GatewayLogin | null>(null);
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  // False once the owner cancels: a cancelled sign-in also ends without an error.
  const watching = useRef(false);
  const active = !!login?.running;
  const github = tool === "github";
  useEffect(() => {
    if (!active) return;
    const timer = setInterval(() => {
      void homeStatus().then((s) => {
        if (!watching.current) return;
        const next = (s.login ?? null) as GatewayLogin | null;
        setLogin(next);
        if (next && !next.running && !next.error) {
          watching.current = false;
          toast(github ? "Signed in to GitHub" : replace ? `Signed in to ${name} again: Home replaced the login` : `Signed in to ${name}: Home keeps the login`);
          setOpen(false);
          setLabel("");
          void qc.invalidateQueries({ queryKey: ["config"] });
          void onDone();
        }
      }, () => undefined);
    }, 1500);
    return () => clearInterval(timer);
  }, [active, name, onDone, qc, replace]);
  const run = (path: string, body: Record<string, unknown>) => {
    setBusy(true);
    return gateway(path, body).then((r) => setLogin(r.login), toastError).finally(() => setBusy(false));
  };
  const start = () => { watching.current = true; void run("/_home/login", replace ? { tool, replace } : { tool, name: label.trim() || null }); };
  // Started once, also under React's double effects in development.
  const startedNow = useRef(false);
  useEffect(() => {
    if (!startNow || startedNow.current) return;
    startedNow.current = true;
    start();
  });
  const failed = login && !login.running ? login.error : null;
  // GitHub has one login and nothing to name: the button starts the sign-in.
  if (github && !active) return <div className="grid gap-1.5">
    <button className="btn btn-sm btn-primary w-fit" disabled={busy} onClick={() => { setOpen(true); start(); }}>{busy ? "Starting…" : "Sign in to GitHub"}</button>
    {open && failed && <span className="text-[12px] text-attn">{failed}</span>}
  </div>;
  if (!open) return <div className="flex flex-wrap gap-2"><button className="btn btn-sm w-fit" onClick={() => setOpen(true)}>Add a {name} login</button></div>;
  return (
    <div className="grid gap-2 rounded-card border border-line-2 p-2.5 text-[13px]">
      {!active ? <>
        {replace
          ? <span className="text-[12px] text-ink-3">Home runs the {name} sign-in itself. Approve it in your browser with the same subscription account; the new login replaces this one, so its profiles and running agents keep it.</span>
          : <>
            <span className="text-[12px] text-ink-3">Home runs the {name} sign-in itself. Approve it in your browser with the subscription account; the login goes straight into Home's vault, with a profile that uses it.</span>
            <label className="grid gap-1"><span className="text-ink-2">Name <span className="text-ink-3">(optional)</span></span><input className="field-input w-[280px] max-w-full" value={label} onChange={(e) => setLabel(e.target.value)} placeholder="Work" /></label>
          </>}
        {failed && <span className="text-[12px] text-attn">{failed}</span>}
        <div className="flex flex-wrap gap-2">
          <button className="btn btn-sm btn-primary" disabled={busy} onClick={start}>{busy ? "Starting…" : `Sign in to ${name}`}</button>
          <button className="btn btn-sm" onClick={() => setOpen(false)}>Cancel</button>
        </div>
        {children}
      </> : <>
        {!login.link ? <span className="text-[12px] text-ink-3">Starting the {name} sign-in…</span>
          : tool === "claude" ? (login.needs_code ? <>
            <span className="text-[12px] text-ink-2">Open the Claude sign-in page, approve, then paste the code it shows:</span>
            <a className="btn btn-sm btn-primary w-fit" href={login.link} target="_blank" rel="noreferrer">Open the sign-in page</a>
            <div className="flex flex-wrap gap-2">
              <input className="field-input w-[360px] max-w-full font-mono text-[12px]" value={code} onChange={(e) => setCode(e.target.value)} placeholder="Paste the code" autoComplete="off" spellCheck={false} />
              <button className="btn btn-sm" disabled={busy || !code.trim()} onClick={() => void run("/_home/code", { code: code.trim() }).then(() => setCode(""))}>Send</button>
            </div>
          </> : <span className="text-[12px] text-ink-3">Finishing the Claude Code sign-in…</span>) : <>
            <span className="text-[12px] text-ink-2">Open the {name} sign-in page and enter this code:</span>
            {login.code && <span className="flex items-center gap-2"><code className="font-mono text-[15px] font-semibold">{login.code}</code><button className="btn btn-sm" onClick={() => void navigator.clipboard.writeText(login.code ?? "").then(() => toast("Copied"))}>Copy</button></span>}
            <a className="btn btn-sm btn-primary w-fit" href={login.link} target="_blank" rel="noreferrer">Open the sign-in page</a>
          </>}
        <span className="text-[12px] text-ink-3">{tool === "claude" ? "The code goes to Claude Code on Home; the token it creates goes straight into the vault." : github ? "The code expires after a few minutes. This updates when you approve it; Home keeps the login encrypted in its bucket." : "The code expires after a few minutes. This updates when you approve it."}</span>
        <button className="btn btn-sm w-fit" disabled={busy} onClick={() => { watching.current = false; void run("/_home/cancel", {}).then(() => { setLogin(null); if (replace) setOpen(false); }); }}>Cancel the sign-in</button>
      </>}
    </div>
  );
}

export function EntryRow({ id, name, detail, note, updatedAt, onDone }: { id: string; name: string; detail: string; note?: string; updatedAt: number; onDone: () => unknown }) {
  return (
    <div className="flex flex-wrap items-center gap-2 text-[13px]">
      <span className="min-w-0 flex-1"><b>{name}</b> <span className="font-mono text-[12px] text-ink-3">{id}</span> <span className="text-[12px] text-ink-3">· {detail} · updated {ago(updatedAt)}</span></span>
      {note && <Badge tone="teal">{note}</Badge>}
      <ConfirmButton icon="trash" consequence={`Deletes ${name} from Home. Sessions that use it fail to start or lose it at their next lease renewal.`} confirmLabel="Delete" onConfirm={() => api.delete(`/api/vault/entries/${id}`).then(onDone, toastError)}>Delete</ConfirmButton>
    </div>
  );
}

/** A harness login of the vault. Refresh (the row's main action) refreshes a Codex login on Home now or checks a
 * Claude token with a one-word Haiku request (unless a valid reading exists), then reads the quota again; the result shows under the row. When the
 * provider refused the login (Refresh, or Home's last quota reading), Home's own sign-in starts for this login on a
 * Space and replaces it in place. */
function LoginRow({ id, name, detail, harness, harnessName, note, updatedAt, onDone }: { id: string; name: string; detail: string; harness: string; harnessName: string; note?: string; updatedAt: number; onDone: () => unknown }) {
  const [result, setResult] = useState<(LoginCheck & { at: number }) | null>(null);
  const [busy, setBusy] = useState(false);
  const [signIn, setSignIn] = useState(false);
  const reading = useStatus().data?.quotas[`vault:${id}`];
  const gatewaySignIn = delegatedAccess() && SIGN_IN[harness];
  const refresh = () => {
    setBusy(true);
    setResult(null);
    void runAction<LoginCheck>("vault.refresh-login", { id }).then((r) => {
      setResult({ ...r, at: Date.now() });
      if (r.sign_in && gatewaySignIn) setSignIn(true);
      return onDone();
    }, toastError).finally(() => setBusy(false));
  };
  const refused = result ? result.sign_in : !!reading?.refused;
  const how = gatewaySignIn ? "Refresh starts a new sign-in on Home." : "Sign in again on Home's setup page.";
  return (
    <div className="grid gap-1.5">
      <div className="group flex flex-wrap items-center gap-2 text-[13px]">
        <span className="min-w-0 flex-1"><b>{name}</b> <span className="font-mono text-[12px] text-ink-3">{id}</span> <span className="text-[12px] text-ink-3">· {detail} · updated {ago(updatedAt)}</span></span>
        {note && <Badge tone="teal">{note}</Badge>}
        <RowActions label={`More actions for ${name}`} width={80} main={<button className="btn btn-sm" disabled={busy || signIn} onClick={refresh}>{busy ? "Refreshing…" : "Refresh"}</button>} more={(close) => <>
          <MenuSection><ConfirmButton icon="trash" consequence={`Deletes ${name} from Home. Sessions that use it fail to start or lose it at their next lease renewal.`} confirmLabel="Delete" onConfirm={() => api.delete(`/api/vault/entries/${id}`).then(() => { close(); return onDone(); }, toastError)}>Delete</ConfirmButton></MenuSection>
        </>} />
      </div>
      {result && !refused && <span className={`text-[12px] ${result.ok ? "text-ink-3" : "text-attn"}`}>{result.ok ? `${result.message} at ${time(result.at)}.` : result.message}</span>}
      {refused && !signIn && <span className="text-[12px] text-attn">{harnessName} refused this login: it needs a new sign-in. {how}{(result?.message ?? reading?.quota_error) && <span className="text-ink-3"> ({result?.message ?? reading?.quota_error})</span>}</span>}
      {signIn && gatewaySignIn && <HomeSignIn tool={gatewaySignIn} name={harnessName} replace={id} startNow onCancel={() => setSignIn(false)} onDone={() => { setSignIn(false); setResult(null); return onDone(); }} />}
    </div>
  );
}

export function AddSecret({ label, kind, hint, multiline, onDone }: { label: string; kind: VaultKind; hint: string; multiline?: boolean; onDone: () => unknown }) {
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const [id, setId] = useState("");
  const [value, setValue] = useState("");
  const [busy, setBusy] = useState(false);
  if (!open) return <button className="btn btn-sm w-fit" onClick={() => setOpen(true)}>{label}</button>;
  const save = () => {
    setBusy(true);
    void api.put(`/api/vault/entries/${id || slug(name)}`, { kind, name, value }).then(() => { toast("Saved on Home"); setOpen(false); setName(""); setId(""); setValue(""); return onDone(); }, toastError).finally(() => setBusy(false));
  };
  return (
    <div className="grid gap-2 rounded-card border border-line-2 p-2.5 text-[13px]">
      <span className="text-[12px] text-ink-3">{hint}</span>
      <div className="flex flex-wrap gap-2">
        <label className="grid gap-1"><span className="text-ink-2">Name</span><input className="field-input" value={name} onChange={(e) => setName(e.target.value)} placeholder={kind === "token" ? "GitHub" : "Personal"} /></label>
        <label className="grid gap-1"><span className="text-ink-2">ID</span><input className="field-input font-mono text-[12px]" value={id || slug(name)} onChange={(e) => setId(slug(e.target.value))} placeholder="github" /></label>
      </div>
      <label className="grid gap-1"><span className="text-ink-2">Secret</span>
        {multiline ? <textarea className="field-input min-h-[90px] font-mono text-[12px]" value={value} onChange={(e) => setValue(e.target.value)} autoComplete="off" spellCheck={false} /> : <input className="field-input font-mono text-[12px]" type="password" value={value} onChange={(e) => setValue(e.target.value)} autoComplete="off" />}
      </label>
      <div className="flex gap-2"><button className="btn btn-sm btn-primary" disabled={busy || !value.trim() || !(id || slug(name))} onClick={save}>Save on Home</button><button className="btn btn-sm" onClick={() => setOpen(false)}>Cancel</button></div>
    </div>
  );
}

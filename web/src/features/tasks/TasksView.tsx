// Tasks: outcomes you committed to, grouped by whose move it is (`/tasks`), and one task (`/tasks/T-12`) with what
// waits for your click, its "done when" notes, its timeline, its links, its description and its sessions. Shared
// workspace records: you and bots with propose access edit, close and reopen them. On the phone it is a page of More.

import { Link, useNavigate, useParams } from "@tanstack/react-router";
import { useVirtualizer } from "@tanstack/react-virtual";
import { memo, useMemo, useRef, useState, type ReactNode } from "react";
import type { Bot } from "@/gen/Bot";
import type { TaskEvent } from "@/gen/TaskEvent";
import { ActionButton } from "@/components/ActionButton";
import { Icon } from "@/components/Icon";
import { Markdown } from "@/components/Markdown";
import { MenuItem } from "@/components/Popover";
import { toast, toastError } from "@/components/Toast";
import { Badge, Count, Empty, ErrorState, FilterChip, FilterChips, Loading, MoreMenu, PageHeader, StatusBadge, type StatusTone } from "@/components/ui";
import { useBots } from "@/lib/bots";
import { ago, when } from "@/lib/format";
import { usePhone } from "@/lib/phone";
import { openExternal } from "@/lib/platform";
import { useSessions } from "@/lib/queries";
import { copyRefLink, openRef } from "@/lib/refActions";
import { GROUPS, dateValue, doneCount, useTask, useTaskMutations, useTasks, type Task, type TaskDetail } from "@/lib/tasks";
import { useScope } from "@/lib/workspace";
import { PhoneHeader } from "@/mobile/PhoneHeader";
import { phoneBack } from "@/mobile/back";

const botName = (bots: Bot[], id: string | null | undefined) => id === "owner" ? "you" : bots.find((b) => b.id === id)?.settings.name ?? (id ? "a bot" : "");

function stateTone(t: Task): StatusTone {
  if (t.state === "done") return "done";
  if (t.state === "dropped") return "idle";
  return t.group === "you" ? "needs" : "idle";
}

function stateLabel(t: Task, bots: Bot[]): string {
  if (t.state === "done") return "Done";
  if (t.state === "dropped") return t.merged_into ? "Merged" : "Dropped";
  if (t.group === "parked") return `Parked until ${when(t.parked_until ?? 0)}`;
  if (t.group === "long_running") return "Long-running";
  if (t.group === "you") return "Waiting on you";
  if (t.group === "bot") return `Waiting on ${botName(bots, t.waiting_bot)}`;
  if (t.group === "others") return t.waiting_note ? `Waiting on ${t.waiting_note}` : "Waiting on others";
  return "Open";
}

type Row = { kind: "head"; id: string; label: string; count: number; folded: boolean } | { kind: "task"; task: Task };

const TaskRow = memo(function TaskRow({ t, waiting, phone }: { t: Task; waiting: number; phone: boolean }) {
  const done = doneCount(t);
  return <Link to="/tasks/$id" params={{ id: t.short }} className="flex h-full min-w-0 flex-col justify-center gap-0.5 border-b border-line-2 px-3 text-ink no-underline hover:bg-chrome" data-tour="tasks.row">
    <span className="flex min-w-0 items-center gap-2">
      <span className="shrink-0 text-[12px] text-ink-3 tabular-nums">{t.short}</span>
      <span className="min-w-0 truncate text-[13px] font-medium">{t.title}</span>
      {waiting > 0 && <Count n={waiting} needs title={`${waiting} waiting for your click`} />}
      {!phone && t.area && <Badge>{t.area}</Badge>}
      {done && <span className="ml-auto shrink-0 text-[12px] text-ink-3 tabular-nums" title="Done-when lines ticked">{done}</span>}
    </span>
    <span className="truncate text-[12px] text-ink-3">{t.latest ? `${t.latest.text} · ${ago(t.latest.happened_at)}` : t.waiting_note || `Opened ${ago(t.created_at)} by ${t.created_by.name}`}</span>
  </Link>;
});

function NewTask({ ws, onDone }: { ws: string; onDone: () => void }) {
  const { create } = useTaskMutations(ws);
  const navigate = useNavigate();
  const [title, setTitle] = useState("");
  const [origin, setOrigin] = useState("");
  const [busy, setBusy] = useState(false);
  return <form className="flex flex-wrap gap-2 rounded-card border border-line p-2" onSubmit={(e) => {
    e.preventDefault();
    setBusy(true);
    void create(title, origin).then((w) => { onDone(); void navigate({ to: "/tasks/$id", params: { id: w.task.short } }); }).catch(toastError).finally(() => setBusy(false));
  }}>
    <input className="field-input min-w-0 flex-1 basis-60" aria-label="Link" placeholder="Paste a Slack or GitHub link (optional)" value={origin} onChange={(e) => setOrigin(e.target.value)} />
    <input autoFocus className="field-input min-w-0 flex-[2] basis-60" aria-label="Title" placeholder="What is the outcome? One line" maxLength={200} value={title} onChange={(e) => setTitle(e.target.value)} />
    <button className="btn btn-sm btn-primary" disabled={busy || !title.trim()}>Create</button>
    <button type="button" className="btn btn-sm" onClick={onDone}>Cancel</button>
  </form>;
}

export function TasksView() {
  const phone = usePhone();
  const scope = useScope();
  const ws = scope.workspace.id;
  const q = useTasks(ws);
  const [open, setOpen] = useState<Set<string>>(() => new Set());
  const [area, setArea] = useState<string | null>(null);
  const [needle, setNeedle] = useState("");
  const [creating, setCreating] = useState(false);
  const tasks = useMemo(() => q.data?.tasks ?? [], [q.data]);
  const today = q.data?.today ?? {};
  const areas = [...new Set(tasks.map((t) => t.area).filter(Boolean))].sort();
  const n = needle.trim().toLowerCase();
  const shown = tasks.filter((t) => (!area || t.area === area) && (!n || `${t.short} ${t.title} ${t.description}`.toLowerCase().includes(n)));
  const rows: Row[] = [];
  for (const g of GROUPS) {
    const list = shown.filter((t) => t.group === g.id);
    if (!list.length) continue;
    const folded = g.folded ? !open.has(g.id) && !n : open.has(g.id);
    rows.push({ kind: "head", id: g.id, label: g.label, count: list.length, folded });
    if (!folded) for (const t of list) rows.push({ kind: "task", task: t });
  }
  const ref = useRef<HTMLDivElement>(null);
  const virtual = useVirtualizer({ count: rows.length, getScrollElement: () => ref.current, estimateSize: (i) => rows[i].kind === "head" ? 32 : phone ? 60 : 52, overscan: 8, useFlushSync: false });
  const toggle = (id: string) => setOpen((s) => { const x = new Set(s); if (x.has(id)) x.delete(id); else x.add(id); return x; });
  const mine = tasks.filter((t) => t.group === "you").length;
  const meta = <span>{tasks.filter((t) => t.state === "open").length} open{mine ? ` · ${mine} waiting on you` : ""}</span>;
  const newButton = <button className="btn btn-sm btn-primary" data-tour="tasks.new" onClick={() => setCreating(true)}><Icon name="plus" size={12} />New task</button>;
  const coverage = q.data?.coverage ?? [];
  return <div className="flex h-full min-h-0 flex-col" data-tour="tasks.page">
    {phone
      ? <PhoneHeader title="Tasks" onBack={() => phoneBack("/more")} subtitle={meta} primary={newButton} />
      : <PageHeader title="Tasks" meta={meta} actions={newButton} intro="Tasks are outcomes you committed to, with the places where they live (Slack threads, issues, pull requests, releases, Local PRs) and a timeline of what happened. You and your bots create, edit, close and reopen them; the assignee keeps a task true. Evidence never closes a task on its own." />}
    <div className="flex min-h-0 w-full max-w-page flex-1 flex-col gap-2 px-5 py-3">
      {creating && <NewTask ws={ws} onDone={() => setCreating(false)} />}
      {(areas.length > 0 || tasks.length > 8) && <div className="flex flex-wrap items-center gap-2">
        {areas.length > 0 && <FilterChips label="Area"><FilterChip active={!area} onClick={() => setArea(null)}>All</FilterChip>{areas.map((a) => <FilterChip key={a} active={area === a} onClick={() => setArea(area === a ? null : a)}>{a}</FilterChip>)}</FilterChips>}
        {tasks.length > 8 && <input className="field-input min-w-0 flex-1" aria-label="Search tasks" placeholder="Search tasks…" value={needle} onChange={(e) => setNeedle(e.target.value)} />}
      </div>}
      {q.isPending ? <Loading what="tasks" /> : q.error ? <ErrorState error={q.error} /> : rows.length === 0 ? <Empty icon="check">{n || area ? "No task matches." : "No tasks yet. Create one with New task, or ask a bot to track a commitment (launchpad task upsert)."}</Empty> : null}
      <div ref={ref} className="min-h-0 flex-1 overflow-auto"><div style={{ height: virtual.getTotalSize(), position: "relative" }}>{virtual.getVirtualItems().map((v) => {
        const r = rows[v.index];
        return <div key={v.key} style={{ position: "absolute", top: v.start, left: 0, width: "100%", height: v.size }}>
          {r.kind === "head"
            ? <button type="button" className="flex h-full w-full items-center gap-2 border-b border-line-2 px-3 text-left text-[12px] font-semibold text-ink-2 hover:bg-chrome" aria-expanded={!r.folded} onClick={() => toggle(r.id)}>
              <Icon name="chev" size={12} className={r.folded ? "-rotate-90" : ""} />{r.label}<span className="font-normal text-ink-3 tabular-nums">{r.count}</span>
            </button>
            : <TaskRow t={r.task} waiting={today[r.task.id] ?? 0} phone={phone} />}
        </div>;
      })}</div></div>
      {coverage.length > 0 && <p className="m-0 text-[12px] text-ink-3" title="Stamped by the routine that scans each source at the end of a run">
        Updated {coverage.map((c, i) => <span key={c.source} className={c.partial ? "text-attn" : ""}>{i ? " · " : ""}{c.source} {ago(c.at)}{c.partial ? " (partial)" : ""}</span>)}
      </p>}
    </div>
  </div>;
}

function Section({ title, children, action }: { title: string; children: ReactNode; action?: ReactNode }) {
  return <section className="grid gap-1.5">
    <h2 className="m-0 flex items-center gap-2 text-[13px] font-semibold text-ink-2">{title}{action && <span className="ml-auto">{action}</span>}</h2>
    {children}
  </section>;
}

function LinkText({ link, children }: { link: string; children?: ReactNode }) {
  const label = children ?? link;
  if (link.startsWith("lp:")) return <button type="button" className="min-w-0 truncate text-left text-teal-ink hover:underline" onClick={() => void openRef(link).catch(toastError)}>{label}</button>;
  if (/^https?:\/\//.test(link)) return <a className="min-w-0 truncate text-teal-ink" href={link} target="_blank" rel="noreferrer" onClick={(e) => { e.preventDefault(); openExternal(link); }}>{label}</a>;
  return <span className="min-w-0 truncate">{label}</span>;
}

function EventRow({ e }: { e: TaskEvent }) {
  const edit = e.kind === "edit" || e.kind === "state";
  return <li className="flex min-w-0 items-baseline gap-2 text-[13px]">
    <span className="w-20 shrink-0 text-[12px] text-ink-3" title={when(e.observed_at)}>{ago(e.happened_at)}</span>
    {!edit && <Badge>{e.kind}</Badge>}
    <span className={`min-w-0 flex-1 ${edit ? "text-ink-3" : ""}`}>{e.link && e.link !== e.text ? <LinkText link={e.link}>{e.text}</LinkText> : e.link ? <LinkText link={e.link} /> : e.text}</span>
    <span className="shrink-0 text-[12px] text-ink-3">{e.by.name}</span>
  </li>;
}

function EditForm({ d, bots, onDone }: { d: TaskDetail; bots: Bot[]; onDone: () => void }) {
  const t = d.task;
  const { set } = useTaskMutations(t.workspace_id);
  const waitingNow = t.waiting_on === "bot" ? t.waiting_bot ?? "" : t.waiting_on;
  const [f, setF] = useState({ title: t.title, description: t.description, waiting: waitingNow, note: t.waiting_note, assignee: t.assignee ?? "", area: t.area, until: dateValue(t.parked_until), long: t.long_running });
  const [busy, setBusy] = useState(false);
  const save = () => {
    const body: Record<string, unknown> = {};
    if (f.title !== t.title) body.title = f.title;
    if (f.description !== t.description) body.description = f.description;
    if (f.waiting !== waitingNow) body.waiting_on = f.waiting || "none";
    if (f.note !== t.waiting_note) body.waiting_note = f.note;
    if (f.assignee !== (t.assignee ?? "")) body.assignee = f.assignee === "owner" ? "you" : f.assignee || "none";
    if (f.area !== t.area) body.area = f.area;
    if (f.until !== dateValue(t.parked_until)) body.until = f.until || "none";
    if (f.long !== t.long_running) body.long_running = f.long;
    setBusy(true);
    void set(t.short, body).then(onDone).catch(toastError).finally(() => setBusy(false));
  };
  const label = "grid gap-1 text-[12px] text-ink-3";
  return <form className="grid gap-2 rounded-card border border-line p-3" onSubmit={(e) => { e.preventDefault(); save(); }}>
    <label className={label}>Title<input className="field-input" maxLength={200} value={f.title} onChange={(e) => setF({ ...f, title: e.target.value })} /></label>
    <label className={label}>Description (Markdown)<textarea className="field-input min-h-24" value={f.description} onChange={(e) => setF({ ...f, description: e.target.value })} /></label>
    <div className="grid gap-2 sm:grid-cols-2">
      <label className={label}>Waiting on<select className="field-input" value={f.waiting} onChange={(e) => setF({ ...f, waiting: e.target.value })}>
        <option value="">Not set</option><option value="you">You</option><option value="others">Others</option>
        {bots.map((b) => <option key={b.id} value={b.id}>{b.settings.name}</option>)}
      </select></label>
      <label className={label}>Waiting for (a person, a release…)<input className="field-input" value={f.note} onChange={(e) => setF({ ...f, note: e.target.value })} /></label>
      <label className={label}>Assignee<select className="field-input" value={f.assignee} onChange={(e) => setF({ ...f, assignee: e.target.value })}>
        <option value="">None</option><option value="owner">You</option>
        {bots.map((b) => <option key={b.id} value={b.id}>{b.settings.name}</option>)}
      </select></label>
      <label className={label}>Area (one word)<input className="field-input" value={f.area} onChange={(e) => setF({ ...f, area: e.target.value })} /></label>
      <label className={label}>Parked until<input type="date" className="field-input" value={f.until} onChange={(e) => setF({ ...f, until: e.target.value })} /></label>
      <label className="flex items-center gap-2 text-[13px]"><input type="checkbox" checked={f.long} onChange={(e) => setF({ ...f, long: e.target.checked })} />Long-running (no end to check)</label>
    </div>
    <div className="flex gap-2"><button className="btn btn-sm btn-primary" disabled={busy || !f.title.trim()}>Save</button><button type="button" className="btn btn-sm" onClick={onDone}>Cancel</button></div>
  </form>;
}

function AskForm({ d, bot, onDone }: { d: TaskDetail; bot: string; onDone: () => void }) {
  const { ask } = useTaskMutations(d.task.workspace_id);
  const navigate = useNavigate();
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  return <form className="grid gap-2 rounded-card border border-line p-3" onSubmit={(e) => {
    e.preventDefault();
    setBusy(true);
    void ask(d.task.short, text).then((r) => { onDone(); void navigate({ to: "/bots/$id", params: { id: r.bot_id }, search: r.thread ? { thread: r.thread } : {} }); }).catch(toastError).finally(() => setBusy(false));
  }}>
    <label className="grid gap-1 text-[12px] text-ink-3">Ask {bot} about this task (its thread of the task, with the task as context)
      <textarea autoFocus className="field-input min-h-20" value={text} onChange={(e) => setText(e.target.value)} />
    </label>
    <div className="flex gap-2"><button className="btn btn-sm btn-primary" disabled={busy || !text.trim()}>Send</button><button type="button" className="btn btn-sm" onClick={onDone}>Cancel</button></div>
  </form>;
}

export function TaskRoute() {
  const { id } = useParams({ strict: false }) as { id?: string };
  const phone = usePhone();
  const scope = useScope();
  const ws = scope.workspace.id;
  const q = useTask(ws, id);
  const bots = (useBots().data ?? []).filter((b) => b.workspace_id === ws);
  const sessions = useSessions().data ?? [];
  const m = useTaskMutations(ws);
  const [panel, setPanel] = useState<"edit" | "ask" | "park" | null>(null);
  const [line, setLine] = useState("");
  const [note, setNote] = useState("");
  const [link, setLink] = useState({ url: "", role: "reference" });
  const [park, setPark] = useState("");
  const d = q.data;
  const t = d?.task;
  const params = t ? { workspace: ws, task: t.short } : undefined;
  const assigneeBot = t?.assignee && t.assignee !== "owner" ? bots.find((b) => b.id === t.assignee) : undefined;
  const run = (p: Promise<unknown>) => void p.catch(toastError);
  const primary = t && params && (t.state === "open"
    ? <ActionButton name="task.set" params={params} body={{ state: "done" }} primary icon="check" title="Close: moves the task to Done (Reopen brings it back with its history)" onDone={() => toast(`${t.short} done`, { label: "Undo", run: () => run(m.set(t.short, { state: "open" })) })}>Close</ActionButton>
    : !t.merged_into && <ActionButton name="task.set" params={params} body={{ state: "open" }} primary icon="refresh" title="Reopen: back in the active list, with its history">Reopen</ActionButton>);
  const menu = (close: () => void) => t && <>
    {assigneeBot && <MenuItem icon={<Icon name="send" size={14} />} label={`Ask ${assigneeBot.settings.name}…`} detail="Its thread of this task" onClick={() => { close(); setPanel("ask"); }} />}
    <MenuItem icon={<Icon name="pencil" size={14} />} label="Edit…" detail="Title, description, waiting on, assignee, area" onClick={() => { close(); setPanel("edit"); }} />
    {t.state === "open" && <MenuItem icon={<Icon name="clock" size={14} />} label={t.parked_until && t.parked_until > Date.now() ? "Unpark" : "Park…"} detail="Out of the active list until a date" onClick={() => { close(); if (t.parked_until && t.parked_until > Date.now()) run(m.set(t.short, { until: "none" })); else setPanel("park"); }} />}
    {t.state === "open" && <MenuItem icon={<Icon name="x" size={14} />} label="Drop" detail="Not doing it; Reopen brings it back" onClick={() => { close(); run(m.set(t.short, { state: "dropped" })); }} />}
    <MenuItem icon={<Icon name="link" size={14} />} label="Copy link" detail={`lp:task/${t.short}`} onClick={() => { close(); void copyRefLink({ kind: "task", id: t.short, title: t.title }); }} />
  </>;
  const title = t ? `${t.short} · ${t.title}` : "Task";
  const meta = t && <>
    {!phone && <Link to="/tasks" className="text-teal-ink">Tasks</Link>}
    <StatusBadge tone={stateTone(t)} label={stateLabel(t, bots)} />
    <span>{t.assignee ? `Assignee: ${botName(bots, t.assignee)}` : "Unassigned"}</span>
    {t.followers.length > 0 && <span>Followers: {t.followers.map((f) => botName(bots, f)).join(", ")}</span>}
    {t.area && <span>{t.area}</span>}
    <span title="When the assignee last rechecked it against its sources">{t.verified_at ? `Verified ${ago(t.verified_at)}` : "Never verified"}</span>
  </>;
  const byId = new Map(sessions.map((s) => [s.id, s]));
  return <div className="flex h-full min-h-0 flex-col" data-tour="task.page">
    {phone
      ? <PhoneHeader title={title} onBack={() => phoneBack("/tasks")} subtitle={meta} primary={primary} actions={t ? menu : undefined} />
      : <PageHeader title={title} meta={meta} actions={t && <>{primary}<MoreMenu label="Task actions">{(close) => menu(close)}</MoreMenu></>} />}
    <div className="min-h-0 flex-1 overflow-auto"><div className="mx-auto flex w-full max-w-text flex-col gap-4 px-5 py-3">
      {q.isPending ? <Loading what="task" /> : q.error ? <ErrorState error={q.error} /> : !d || !t ? <Empty>This task does not exist in this workspace.</Empty> : <>
        {d.redirected_from && <p className="m-0 text-[12px] text-ink-3">{d.redirected_from} was merged into this task.</p>}
        {panel === "edit" && <EditForm d={d} bots={bots} onDone={() => setPanel(null)} />}
        {panel === "ask" && assigneeBot && <AskForm d={d} bot={assigneeBot.settings.name} onDone={() => setPanel(null)} />}
        {panel === "park" && <form className="flex flex-wrap items-center gap-2" onSubmit={(e) => { e.preventDefault(); void m.set(t.short, { until: park }).then(() => setPanel(null)).catch(toastError); }}>
          <label className="text-[13px]" htmlFor="task-park">Parked until</label><input id="task-park" type="date" className="field-input" value={park} onChange={(e) => setPark(e.target.value)} />
          <button className="btn btn-sm" disabled={!park}>Park</button><button type="button" className="btn btn-sm" onClick={() => setPanel(null)}>Cancel</button>
        </form>}
        {d.today.length > 0 && <Section title={`Waiting for your click · ${d.today.length}`}>
          <ul className="m-0 grid gap-1 p-0">{d.today.map((i) => <li key={i.id} className="flex min-w-0 items-center gap-2 rounded-control border border-line px-2 py-1.5">
            <span className="min-w-0 flex-1"><span className="block truncate text-[13px] font-medium">{i.title}</span><span className="block truncate text-[12px] text-ink-3">{i.detail}</span></span>
            <Link to="/" search={{ card: i.id }} className="btn btn-sm">Open</Link>
          </li>)}</ul>
        </Section>}
        <Section title="Done when">
          {t.done_when.length === 0 && <p className="m-0 text-[12px] text-ink-3">No completion notes{t.long_running ? ": a long-running task" : ""}.</p>}
          <ul className="m-0 grid gap-1 p-0">{t.done_when.map((l, i) => <li key={l.text} className="flex min-w-0 items-center gap-2 text-[13px]">
            <input type="checkbox" aria-label={l.text} checked={l.done} onChange={() => run(m.set(t.short, l.done ? { untick: [String(i + 1)] } : { tick: [String(i + 1)] }))} />
            <span className={`min-w-0 flex-1 ${l.done ? "text-ink-3 line-through" : ""}`}>{l.text}</span>
            {l.link && <LinkText link={l.link}>evidence</LinkText>}
          </li>)}</ul>
          <form className="flex gap-2" onSubmit={(e) => { e.preventDefault(); void m.set(t.short, { add_line: [line] }).then(() => setLine("")).catch(toastError); }}>
            <input className="field-input min-w-0 flex-1" aria-label="New done-when line" placeholder="Add a line, such as “PR merged” or “Thread told”" value={line} onChange={(e) => setLine(e.target.value)} />
            <button className="btn btn-sm" disabled={!line.trim()}>Add</button>
          </form>
        </Section>
        <Section title="Timeline">
          <ul className="m-0 grid gap-1 p-0">{d.events.map((e) => <EventRow key={e.id} e={e} />)}</ul>
          <form className="flex gap-2" onSubmit={(e) => { e.preventDefault(); void m.event(t.short, { kind: "note", text: note }).then(() => setNote("")).catch(toastError); }}>
            <input className="field-input min-w-0 flex-1" aria-label="Note" placeholder="Add a note to the timeline" value={note} onChange={(e) => setNote(e.target.value)} />
            <button className="btn btn-sm" disabled={!note.trim()}>Add</button>
          </form>
        </Section>
        <Section title="Links">
          {t.resources.length === 0 && <p className="m-0 text-[12px] text-ink-3">No links yet.</p>}
          <ul className="m-0 grid gap-1 p-0">{t.resources.map((r) => <li key={r.key} className="flex min-w-0 items-center gap-2 text-[13px]">
            <Badge>{r.role}</Badge><LinkText link={r.url}>{r.title ?? r.key.replace(/^(github|url):/, "")}</LinkText>
            <button type="button" className="ml-auto shrink-0 text-[12px] text-ink-3 hover:text-ink" aria-label={`Remove ${r.key}`} title="Remove this link" onClick={() => run(m.removeResource(t.short, r.url))}><Icon name="x" size={12} /></button>
          </li>)}</ul>
          <form className="flex flex-wrap gap-2" onSubmit={(e) => { e.preventDefault(); void m.addResource(t.short, link.url, link.role).then(() => setLink({ url: "", role: link.role })).catch(toastError); }}>
            <input className="field-input min-w-0 flex-1 basis-60" aria-label="Link to add" placeholder="A URL, owner/repo#N or an lp: ID" value={link.url} onChange={(e) => setLink({ ...link, url: e.target.value })} />
            <select className="field-input" aria-label="Role" value={link.role} onChange={(e) => setLink({ ...link, role: e.target.value })}>{["origin", "work", "outcome", "reference"].map((r) => <option key={r} value={r}>{r}</option>)}</select>
            <button className="btn btn-sm" disabled={!link.url.trim()}>Add</button>
          </form>
        </Section>
        {t.description.trim() && <Section title="Description"><Markdown text={t.description} className="text-[13px]" /></Section>}
        {d.sessions.length > 0 && <Section title={`Sessions · ${d.sessions.length}`}>
          <ul className="m-0 grid gap-1 p-0">{d.sessions.map((sid) => { const s = byId.get(sid); return <li key={sid} className="truncate text-[13px]"><Link to="/agents" search={{ session: sid }} className="text-teal-ink">{s?.title ?? sid}</Link>{s && <span className="text-[12px] text-ink-3"> · {ago(s.status_since)}</span>}</li>; })}</ul>
        </Section>}
        {d.keys.length > 0 && <p className="m-0 break-all text-[12px] text-ink-3" title="Stable identifiers bots use to find this task again">Keys: {d.keys.join(", ")}</p>}
      </>}
    </div></div>
  </div>;
}

// Tasks: the workspace's shared todo list (`/tasks`) and one task (`/tasks/T-12`). A task is a title, a done checkbox,
// free-form notes and links; you and agents read and write the same list. Quick add creates a task from its title and
// keeps focus in the field; the checkbox works from the list; the editor saves as you type. On the laptop the open
// task shows beside the list; on the phone it opens over it (Tasks is a page of More).

import { Link, useNavigate, useParams } from "@tanstack/react-router";
import { useVirtualizer } from "@tanstack/react-virtual";
import { memo, useEffect, useMemo, useRef, useState } from "react";
import { ActionButton } from "@/components/ActionButton";
import { Icon } from "@/components/Icon";
import { MenuItem } from "@/components/Popover";
import { toastError } from "@/components/Toast";
import { Empty, ErrorState, IconButton, Loading, MoreMenu, PageHeader } from "@/components/ui";
import { usePhone } from "@/lib/phone";
import { openExternal } from "@/lib/platform";
import { copyRefLink, openRef } from "@/lib/refActions";
import { linkLabel, useTask, useTaskMutations, useTasks, type Task } from "@/lib/tasks";
import { useScope } from "@/lib/workspace";
import { PhoneHeader } from "@/mobile/PhoneHeader";
import { phoneBack } from "@/mobile/back";

type Row = { kind: "head"; label: string } | { kind: "task"; task: Task };

const TaskRow = memo(function TaskRow({ t, selected, onToggle }: { t: Task; selected: boolean; onToggle: (t: Task) => void }) {
  return <div className={`flex h-full min-w-0 items-center gap-2.5 border-b border-line-2 px-3 ${selected ? "bg-chrome" : "hover:bg-chrome"}`} data-tour="tasks.row">
    <input type="checkbox" className="size-4 shrink-0 cursor-pointer" aria-label={t.done ? `Reopen ${t.short}` : `Done: ${t.short}`} checked={t.done} onChange={() => onToggle(t)} />
    <Link to="/tasks/$id" params={{ id: t.short }} className="flex h-full min-w-0 flex-1 items-center gap-2 text-ink no-underline">
      <span className={`min-w-0 flex-1 truncate text-[13px] ${t.done ? "text-ink-3 line-through" : ""}`}>{t.title}</span>
      {t.links.length > 0 && <Icon name="link" size={12} className="shrink-0 text-ink-3" />}
      <span className="shrink-0 text-[12px] text-ink-3 tabular-nums">{t.short}</span>
    </Link>
  </div>;
});

/** Quick add: Enter creates the task at the top; nothing opens and focus stays, so several can be typed in a row. */
function QuickAdd({ ws }: { ws: string }) {
  const { create } = useTaskMutations(ws);
  const [title, setTitle] = useState("");
  return <form className="flex gap-2" data-tour="tasks.new" onSubmit={(e) => {
    e.preventDefault();
    const t = title.trim();
    if (!t) return;
    setTitle("");
    void create(t).catch((err) => { setTitle(t); toastError(err); });
  }}>
    <input className="field-input min-w-0 flex-1" aria-label="New task title" placeholder="Add a task, then Enter" maxLength={300} value={title} onChange={(e) => setTitle(e.target.value)} />
  </form>;
}

function TaskList({ ws, selected }: { ws: string; selected?: string }) {
  const phone = usePhone();
  const q = useTasks(ws);
  const m = useTaskMutations(ws);
  const tasks = useMemo(() => q.data?.tasks ?? [], [q.data]);
  const open = tasks.filter((t) => !t.done);
  const done = tasks.filter((t) => t.done);
  const rows: Row[] = [...open.map((task) => ({ kind: "task" as const, task })), ...(done.length ? [{ kind: "head" as const, label: `Done · ${done.length}` }] : []), ...done.map((task) => ({ kind: "task" as const, task }))];
  const ref = useRef<HTMLDivElement>(null);
  const virtual = useVirtualizer({ count: rows.length, getScrollElement: () => ref.current, estimateSize: (i) => rows[i].kind === "head" ? 34 : phone ? 48 : 40, overscan: 10, useFlushSync: false });
  const toggle = useMemo(() => (t: Task) => void m.set(t.short, { done: !t.done }).catch(toastError), [m]);
  const meta = <span>{open.length} open</span>;
  return <div className="flex h-full min-h-0 min-w-0 flex-col" data-tour="tasks.page">
    {phone
      ? <PhoneHeader title="Tasks" onBack={() => phoneBack("/more")} subtitle={meta} />
      : <PageHeader title="Tasks" meta={meta} intro="A todo list shared by you and your agents: a title, a checkbox, notes and links. Agents read and write it with `launchpad task`." />}
    <div className="flex min-h-0 w-full flex-1 flex-col gap-2 px-5 py-3">
      <QuickAdd ws={ws} />
      {q.isPending ? <Loading what="tasks" /> : q.error ? <ErrorState error={q.error} /> : open.length === 0 && <Empty icon="check">Nothing open.</Empty>}
      <div ref={ref} className="min-h-0 flex-1 overflow-auto"><div style={{ height: virtual.getTotalSize(), position: "relative" }}>{virtual.getVirtualItems().map((v) => {
        const r = rows[v.index];
        return <div key={v.key} style={{ position: "absolute", top: v.start, left: 0, width: "100%", height: v.size }}>
          {r.kind === "head"
            ? <div className="flex h-full items-end px-3 pb-1 text-[11px] font-semibold tracking-wide text-ink-3 uppercase">{r.label}</div>
            : <TaskRow t={r.task} selected={!phone && r.task.short === selected} onToggle={toggle} />}
        </div>;
      })}</div></div>
    </div>
  </div>;
}

function LinkRow({ url, onRemove }: { url: string; onRemove: () => void }) {
  const label = linkLabel(url);
  const open = url.startsWith("lp:") ? () => void openRef(url).catch(toastError) : /^https?:\/\//.test(url) ? () => openExternal(url) : null;
  return <li className="flex min-w-0 items-center gap-2 text-[13px]">
    {open ? <a className="min-w-0 flex-1 truncate text-teal-ink" href={url} title={url} onClick={(e) => { e.preventDefault(); open(); }}>{label}</a> : <span className="min-w-0 flex-1 truncate" title={url}>{label}</span>}
    <IconButton icon="x" label={`Remove ${label}`} onClick={onRemove} />
  </li>;
}

const conflicted = (e: unknown) => e instanceof Error && /changed meanwhile/.test(e.message);

/** One task: title and notes save as you type; a link is added by pasting it and pressing Enter. */
function TaskEditor({ ws, t }: { ws: string; t: Task }) {
  const m = useTaskMutations(ws);
  const [title, setTitle] = useState(t.title);
  const [notes, setNotes] = useState(t.notes);
  const [link, setLink] = useState("");
  // What Home holds as far as this editor knows: a save sends it as the notes it replaces.
  const saved = useRef({ title: t.title, notes: t.notes });
  const [theirs, setTheirs] = useState<string | null>(null);
  // Changes from elsewhere (an agent, another window) show when this field has no unsaved typing.
  useEffect(() => {
    const [cleanTitle, cleanNotes] = [title === saved.current.title, notes === saved.current.notes];
    if (cleanTitle) { saved.current.title = t.title; setTitle(t.title); }
    if (cleanNotes) { saved.current.notes = t.notes; setNotes(t.notes); }
  }, [t.title, t.notes]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    const v = title.trim();
    if (!v || v === saved.current.title) return;
    const id = setTimeout(() => void m.set(t.short, { title: v }).then((w) => { saved.current.title = w.task.title; }).catch(toastError), 500);
    return () => clearTimeout(id);
  }, [title]); // eslint-disable-line react-hooks/exhaustive-deps
  const saveNotes = (text: string, base: string) => m.set(t.short, { notes: text, notes_base: base }).then((w) => { saved.current.notes = w.task.notes; setTheirs(null); });
  useEffect(() => {
    if (theirs !== null || notes.trimEnd() === saved.current.notes.trimEnd()) return;
    const id = setTimeout(() => void saveNotes(notes, saved.current.notes).catch((e) => {
      if (!conflicted(e)) return toastError(e);
      void m.get(t.short).then((fresh) => setTheirs(fresh.notes)).catch(toastError);
    }), 700);
    return () => clearTimeout(id);
  }, [notes, theirs]); // eslint-disable-line react-hooks/exhaustive-deps
  return <div className="mx-auto flex w-full max-w-text flex-col gap-4 px-5 py-4">
    <div className="flex items-center gap-2.5">
      <input type="checkbox" className="size-4 shrink-0 cursor-pointer" aria-label={t.done ? "Reopen" : "Done"} title={t.done ? "Done: untick to reopen" : "Tick when done"} checked={t.done} onChange={() => void m.set(t.short, { done: !t.done }).catch(toastError)} />
      <input className={`field-input min-w-0 flex-1 text-[15px] font-semibold ${t.done ? "text-ink-3 line-through" : ""}`} aria-label="Title" maxLength={300} value={title} onChange={(e) => setTitle(e.target.value)} />
    </div>
    <label className="grid gap-1.5">
      <span className="text-[11px] font-semibold tracking-wide text-ink-3 uppercase">Notes</span>
      <textarea className="field-input min-h-40 resize-y text-[13px] leading-relaxed" placeholder="Anything worth remembering" value={notes} onChange={(e) => setNotes(e.target.value)} />
    </label>
    {theirs !== null && <div className="flex flex-wrap items-center gap-2 rounded-control border border-attn px-3 py-2 text-[12px]">
      <span className="min-w-0 flex-1">Someone else changed these notes meanwhile.</span>
      <button type="button" className="btn btn-sm" onClick={() => { saved.current.notes = theirs; setNotes(theirs); setTheirs(null); }}>Use theirs</button>
      <button type="button" className="btn btn-sm" onClick={() => void saveNotes(notes, theirs).catch(toastError)}>Keep mine</button>
    </div>}
    <section className="grid gap-1.5">
      <span className="text-[11px] font-semibold tracking-wide text-ink-3 uppercase">Links</span>
      {t.links.length > 0 && <ul className="m-0 grid gap-1 p-0">{t.links.map((l) => <LinkRow key={l.key} url={l.url} onRemove={() => void m.removeLink(t.short, l.url).catch(toastError)} />)}</ul>}
      <form onSubmit={(e) => { e.preventDefault(); const v = link.trim(); if (v) void m.addLink(t.short, v).then(() => setLink("")).catch(toastError); }}>
        <input className="field-input w-full" aria-label="Add a link" placeholder="Paste a link, then Enter" value={link} onChange={(e) => setLink(e.target.value)} />
      </form>
    </section>
  </div>;
}

function TaskPane({ ws, id }: { ws: string; id: string }) {
  const phone = usePhone();
  const navigate = useNavigate();
  const q = useTask(ws, id);
  const t = q.data;
  const menu = (close: () => void) => t && <>
    <MenuItem icon={<Icon name="link" size={14} />} label="Copy link" detail={`lp:task/${t.short}`} onClick={() => { close(); void copyRefLink({ kind: "task", id: t.short, title: t.title }); }} />
  </>;
  const remove = t && <ActionButton name="task.delete" params={{ workspace: ws, task: t.short }} icon="trash" onDone={() => void navigate({ to: "/tasks" })}>Delete</ActionButton>;
  return <div className="flex h-full min-h-0 min-w-0 flex-col" data-tour="task.page">
    {phone
      ? <PhoneHeader title={t ? t.short : "Task"} onBack={() => phoneBack("/tasks")} primary={remove} actions={t ? menu : undefined} />
      : <header className="flex h-12 shrink-0 items-center gap-2 border-b border-line-2 px-4 text-[12px] text-ink-3">
        <span className="tabular-nums">{t?.short ?? id}</span><span className="flex-1" />{remove}{t && <MoreMenu label="Task actions">{(close) => menu(close)}</MoreMenu>}
        <Link to="/tasks" className="btn btn-sm" aria-label="Close" title="Close"><Icon name="x" size={12} /></Link>
      </header>}
    <div className="min-h-0 flex-1 overflow-auto">
      {q.isPending ? <Loading what="task" /> : q.error ? <ErrorState error={q.error} /> : !t ? <Empty>This task does not exist in this workspace.</Empty> : <TaskEditor key={t.id} ws={ws} t={t} />}
    </div>
  </div>;
}

function TasksPage({ id }: { id?: string }) {
  const phone = usePhone();
  const ws = useScope().workspace.id;
  if (phone) return id ? <TaskPane ws={ws} id={id} /> : <TaskList ws={ws} />;
  return <div className="flex h-full min-h-0">
    <div className={`min-h-0 min-w-0 ${id ? "w-[clamp(300px,40%,480px)] shrink-0 border-r border-line-2" : "flex-1"}`}><TaskList ws={ws} selected={id} /></div>
    {id && <div className="min-h-0 min-w-0 flex-1"><TaskPane ws={ws} id={id} /></div>}
  </div>;
}

export function TasksView() {
  return <TasksPage />;
}

export function TaskRoute() {
  const { id } = useParams({ strict: false }) as { id?: string };
  return <TasksPage id={id} />;
}

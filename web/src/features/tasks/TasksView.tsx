// Tasks: the workspace's shared todo list (`/tasks`) and one task (`/tasks/T-12`). A task is a title, a done checkbox,
// free-form notes and links; you and agents read and write the same list. Quick add creates a task from its title and
// keeps focus in the field; the checkbox works from the list. A task shows its title and notes as Markdown; Edit turns
// them into fields saved by Save, and + reveals the field that adds a link. On the laptop the open task shows beside
// the list; on the phone it opens over it (Tasks is a page of More). ⋯ → Send to… attaches the task (`lp:task/T-12`)
// to a new agent's composer, a bot's new chat or a recent chat, and only opens it: the owner reviews and sends.

import { Link, useNavigate, useParams } from "@tanstack/react-router";
import { useVirtualizer } from "@tanstack/react-virtual";
import { memo, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ActionButton } from "@/components/ActionButton";
import { Icon } from "@/components/Icon";
import { Markdown } from "@/components/Markdown";
import { MenuItem, Popover } from "@/components/Popover";
import { toastError } from "@/components/Toast";
import { Empty, ErrorState, IconButton, Loading, PageHeader } from "@/components/ui";
import { EMPTY_CONTEXT } from "@/features/agents/MessageContext";
import { NEW_THREAD } from "@/features/chat/BotThreads";
import { useChats } from "@/features/chats/data";
import { useBots } from "@/lib/bots";
import { ago } from "@/lib/format";
import { readDraft, useKeptDraft } from "@/lib/keptDraft";
import { usePhone } from "@/lib/phone";
import { openExternal } from "@/lib/platform";
import { copyRefLink, openRef } from "@/lib/refActions";
import { linkLabel, taskRef, useTask, useTaskMutations, useTasks, type Task } from "@/lib/tasks";
import { useScope } from "@/lib/workspace";
import { PhoneHeader } from "@/mobile/PhoneHeader";
import { Sheet } from "@/mobile/Sheet";
import { useComposer } from "@/stores/composer";
import { useChatHandoff } from "@/stores/messages";
import { phoneBack } from "@/mobile/back";

type Row = { kind: "head"; label: string } | { kind: "task"; task: Task };

const TaskRow = memo(function TaskRow({ t, selected, onToggle }: { t: Task; selected: boolean; onToggle: (t: Task) => void }) {
  return <div className={`flex h-full min-w-0 items-center gap-1.5 border-b border-line-2 px-3 ${selected ? "bg-chrome" : "hover:bg-chrome"}`} data-tour="tasks.row">
    <label className="-ml-1.5 flex size-7 shrink-0 cursor-pointer items-center justify-center" title={t.done ? "Untick to reopen" : "Tick when done"}>
      <input type="checkbox" className="size-4 cursor-pointer" aria-label={t.done ? `Reopen ${t.short}` : `Done: ${t.short}`} checked={t.done} onChange={() => onToggle(t)} />
    </label>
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
      {q.isPending ? <Loading what="tasks" /> : q.error ? <ErrorState error={q.error} /> : open.length === 0 && <Empty icon="check">Nothing open. Type a title above to add a task.</Empty>}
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
  return <li className="flex min-w-0 items-center gap-2 rounded-control px-1 text-[13px] hover:bg-chrome">
    <Icon name="link" size={12} className="shrink-0 text-ink-3" />
    {open ? <a className="min-w-0 flex-1 truncate text-teal-ink" href={url} title={url} onClick={(e) => { e.preventDefault(); open(); }}>{label}</a> : <span className="min-w-0 flex-1 truncate" title={url}>{label}</span>}
    <IconButton icon="x" label={`Remove ${label}`} onClick={onRemove} />
  </li>;
}

const SectionLabel = ({ children }: { children: ReactNode }) => <span className="text-[11px] font-semibold tracking-wide text-ink-3 uppercase">{children}</span>;

/** Links: the list, and + reveals the field (a URL, owner/repo#12 or an lp: ID); Enter adds it and hides the field. */
function TaskLinks({ ws, t }: { ws: string; t: Task }) {
  const m = useTaskMutations(ws);
  const [adding, setAdding] = useState(false);
  const [link, setLink] = useState("");
  const [busy, setBusy] = useState(false);
  const cancel = () => { setAdding(false); setLink(""); };
  return <section className="grid gap-1.5" data-tour="task.links">
    <div className="flex min-h-7 items-center gap-2">
      <SectionLabel>Links{t.links.length > 0 && ` · ${t.links.length}`}</SectionLabel>
      <span className="flex-1" />
      {!adding && <IconButton icon="plus" label="Add link" onClick={() => setAdding(true)} />}
    </div>
    {t.links.length > 0
      ? <ul className="m-0 grid gap-0.5 p-0">{t.links.map((l) => <LinkRow key={l.key} url={l.url} onRemove={() => void m.removeLink(t.short, l.url).catch(toastError)} />)}</ul>
      : !adding && <p className="m-0 text-[12px] text-ink-3">No links.</p>}
    {adding && <form className="flex items-center gap-2" onSubmit={(e) => {
      e.preventDefault();
      const v = link.trim();
      if (!v || busy) return;
      setBusy(true);
      void m.addLink(t.short, v).then(cancel).catch(toastError).finally(() => setBusy(false));
    }}>
      <input autoFocus className="field-input min-w-0 flex-1" aria-label="Link to add" placeholder="URL, owner/repo#12 or lp: ID" value={link} disabled={busy} onChange={(e) => setLink(e.target.value)} onKeyDown={(e) => { if (e.key === "Escape") cancel(); }} />
      <button type="submit" className="btn btn-sm" disabled={busy || !link.trim()}>Add</button>
      <IconButton icon="x" label="Cancel" onClick={cancel} />
    </form>}
  </section>;
}

const conflicted = (e: unknown) => e instanceof Error && /changed meanwhile/.test(e.message);
const draftKey = (t: Pick<Task, "id" | "updated_at">, field: "title" | "notes") => `task.${t.id}@${t.updated_at}.${field}`;
/** Whether this window keeps unsaved edits of this version of the task (the editor then opens again). */
const hasDraft = (t: Task) => readDraft(draftKey(t, "title")) !== null || readDraft(draftKey(t, "notes")) !== null;

/** Edit mode: the title and the notes as fields, saved together by Save. The notes save is refused when someone
 * else changed them since editing started; Launchpad then offers their text or yours. */
function TaskEditor({ ws, t, onClose }: { ws: string; t: Task; onClose: () => void }) {
  const m = useTaskMutations(ws);
  // The version this edit started from: the drafts are kept under it, and the notes save names it as their base.
  const [start] = useState(() => ({ id: t.id, updated_at: t.updated_at, title: t.title, notes: t.notes }));
  const title = useKeptDraft(draftKey(start, "title"), start.title);
  const notes = useKeptDraft(draftKey(start, "notes"), start.notes);
  const [base, setBase] = useState(start.notes);
  const [theirs, setTheirs] = useState<string | null>(null);
  const done = () => { title.clear(); notes.clear(); onClose(); };
  const body = () => {
    const b: Record<string, unknown> = {};
    const v = title.text.trim();
    if (v && v !== start.title) b.title = v;
    if (notes.text.trimEnd() !== base.trimEnd()) { b.notes = notes.text; b.notes_base = base; }
    return b;
  };
  const empty = !title.text.trim();
  return <div className="grid gap-3">
    <label className="grid gap-1.5">
      <SectionLabel>Title</SectionLabel>
      <input autoFocus className="field-input min-w-0 text-[15px] font-semibold" aria-label="Title" maxLength={300} value={title.text} onChange={(e) => title.setText(e.target.value)} />
    </label>
    <label className="grid gap-1.5">
      <span className="flex items-center gap-2"><SectionLabel>Notes</SectionLabel><span className="text-[11px] text-ink-3">Markdown</span></span>
      <textarea className="field-input min-h-48 resize-y font-mono text-[13px] leading-relaxed" aria-label="Notes" placeholder="Anything worth remembering" value={notes.text} onChange={(e) => notes.setText(e.target.value)} />
    </label>
    {theirs !== null && <div className="flex flex-wrap items-center gap-2 rounded-control border border-attn px-3 py-2 text-[12px]">
      <span className="min-w-0 flex-1">Someone else changed these notes meanwhile.</span>
      <button type="button" className="btn btn-sm" onClick={() => { notes.setText(theirs); setBase(theirs); setTheirs(null); }}>Use theirs</button>
      <button type="button" className="btn btn-sm" onClick={() => { setBase(theirs); setTheirs(null); }}>Keep mine</button>
    </div>}
    <div className="flex flex-wrap items-center justify-end gap-2">
      {(title.kept || notes.kept) && <span className="mr-auto text-[12px] text-ink-3">Draft kept</span>}
      <button type="button" className="btn btn-sm" onClick={done}>Cancel</button>
      <ActionButton name="task.set" primary params={{ workspace: ws, task: t.short }} disabled={empty || theirs !== null || Object.keys(body()).length === 0} body={body}
        onDone={async () => { await m.refresh(); done(); }}
        onError={(e) => {
          if (!conflicted(e)) return toastError(e);
          void m.get(t.short).then((fresh) => setTheirs(fresh.notes)).catch(toastError);
        }} />
    </div>
  </div>;
}

/** View mode: the title and the notes rendered as Markdown, the done checkbox and the links. */
function TaskBody({ ws, t, editing, onClose }: { ws: string; t: Task; editing: boolean; onClose: () => void }) {
  const m = useTaskMutations(ws);
  const check = <label className="-ml-1.5 flex size-7 shrink-0 cursor-pointer items-center justify-center" title={t.done ? "Done: untick to reopen" : "Tick when done"}>
    <input type="checkbox" className="size-4 cursor-pointer" aria-label={t.done ? "Reopen" : "Done"} checked={t.done} onChange={() => void m.set(t.short, { done: !t.done }).catch(toastError)} />
  </label>;
  return <div className="mx-auto flex w-full max-w-text flex-col gap-5 px-5 py-4">
    {editing ? <TaskEditor ws={ws} t={t} onClose={onClose} /> : <>
      <div className="flex items-center gap-2.5">
        {check}
        <Markdown text={t.title} className={`min-w-0 flex-1 text-[18px] leading-snug font-semibold break-words ${t.done ? "text-ink-3 line-through" : ""}`} />
      </div>
      <div className="flex flex-wrap items-center gap-x-2 text-[12px] text-ink-3">
        <span className="tabular-nums">{t.short}</span><span>·</span>
        {t.done && t.done_at ? <span>Done {ago(t.done_at)}</span> : <span>Added {ago(t.created_at)}</span>}
        {t.updated_at > t.created_at + 60_000 && <><span>·</span><span>Edited {ago(t.updated_at)}</span></>}
      </div>
      <section className="grid gap-1.5" data-tour="task.notes">
        <SectionLabel>Notes</SectionLabel>
        {t.notes.trim() ? <Markdown text={t.notes} className="text-[13px]" /> : <p className="m-0 text-[12px] text-ink-3">No notes. Edit adds some.</p>}
      </section>
    </>}
    <TaskLinks ws={ws} t={t} />
  </div>;
}

/** Send to…: where the task goes as context. Each choice only opens a composer with the task attached (a new agent's,
 * a bot's new chat, a recent chat); nothing is sent until the owner presses Send or Launch there. */
function SendTargets({ ws, t, done }: { ws: string; t: Task; done: () => void }) {
  const navigate = useNavigate();
  const bots = (useBots().data ?? []).filter((b) => b.workspace_id === ws);
  const recent = useChats().chats.flatMap((c) => c.kind === "thread" && !c.archived ? [c] : []).slice(0, 5);
  const ref = taskRef(t);
  const toChat = (bot: string, thread: string) => {
    useChatHandoff.getState().hand(bot, thread, { ...EMPTY_CONTEXT, refs: [ref] });
    done();
    void navigate({ to: "/bots/$id", params: { id: bot }, search: { thread } as never });
  };
  const toAgent = () => {
    done();
    const c = useComposer.getState();
    c.start({ refs: [ref] });
    c.setMinimized(false);
  };
  return <div className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-px" data-tour="task.send">
    <p className="m-0 px-[9px] py-1 text-[12px] text-ink-3">Attaches {t.short} and opens the box. Nothing is sent until you send it.</p>
    <MenuItem icon={<Icon name="play" size={12} />} label="New agent" detail="The launch composer, with the task as context" onClick={toAgent} />
    {recent.length > 0 && <div className="px-[9px] pt-2 pb-1 seclabel">Recent chats</div>}
    {recent.map((c) => <MenuItem key={c.id} icon={<Icon name="comment" size={12} />} label={c.title} detail={c.participants.map((b) => b.settings.name).join(", ")} onClick={() => toChat(c.bot.id, c.thread)} />)}
    {bots.length > 0 && <div className="px-[9px] pt-2 pb-1 seclabel">New chat with</div>}
    {bots.map((b) => <MenuItem key={b.id} icon={<Icon name="agents" size={12} />} label={b.settings.name} onClick={() => toChat(b.id, NEW_THREAD)} />)}
  </div>;
}

function TaskPane({ ws, id }: { ws: string; id: string }) {
  const phone = usePhone();
  const navigate = useNavigate();
  const q = useTask(ws, id);
  const t = q.data;
  // Edit mode opens again when this window keeps unsaved edits of this task.
  const [editing, setEditing] = useState<string | null>(null);
  useEffect(() => { if (t && hasDraft(t)) setEditing(t.id); }, [t?.id]); // eslint-disable-line react-hooks/exhaustive-deps
  const isEditing = !!t && editing === t.id;
  // Send to…: on the laptop the ⋯ menu shows the destinations in place; on the phone they open in a sheet.
  const [mode, setMode] = useState<"menu" | "send">("menu");
  const [sheet, setSheet] = useState(false);
  const menu = (close: () => void) => t && (mode === "send" ? <>
    <MenuItem icon={<Icon name="chev" size={12} className="rotate-90" />} label="Back" onClick={() => setMode("menu")} />
    <SendTargets ws={ws} t={t} done={close} />
  </> : <>
    <MenuItem icon={<Icon name="send" size={14} />} label="Send to…" detail="A new agent or a chat, with this task as context" onClick={() => { if (phone) { close(); setSheet(true); } else setMode("send"); }} />
    <MenuItem icon={<Icon name="link" size={14} />} label="Copy link" detail={`lp:task/${t.short}`} onClick={() => { close(); void copyRefLink({ kind: "task", id: t.short, title: t.title }); }} />
  </>);
  const tools = t && <>
    {!isEditing && <button type="button" className="btn btn-sm" title="Change the title and the notes" onClick={() => setEditing(t.id)}><Icon name="pencil" size={12} />Edit</button>}
    <ActionButton name="task.delete" params={{ workspace: ws, task: t.short }} icon="trash" onDone={() => void navigate({ to: "/tasks" })}>Delete</ActionButton>
  </>;
  return <div className="flex h-full min-h-0 min-w-0 flex-col" data-tour="task.page">
    {phone
      ? <PhoneHeader title={t ? t.short : "Task"} onBack={() => phoneBack("/tasks")} primary={tools} actions={t ? menu : undefined} />
      : <header className="flex h-12 shrink-0 items-center gap-2 border-b border-line-2 px-4 text-[12px] text-ink-3">
        <span className="tabular-nums">{t?.short ?? id}</span>{isEditing && <span>· Editing</span>}<span className="flex-1" />{tools}{t && <Popover viewport align="right" width={300} label="Task actions" trigger={({ open, toggle }) => <IconButton icon="more" label="Task actions" data-tour="task.more" aria-expanded={open} aria-haspopup="dialog" onClick={() => { setMode("menu"); toggle(); }} />}>
          {(close) => <div className="grid gap-px">{menu(close)}</div>}
        </Popover>}
        <Link to="/tasks" className="btn btn-sm" aria-label="Close" title="Close"><Icon name="x" size={12} /></Link>
      </header>}
    <div className="min-h-0 flex-1 overflow-auto">
      {sheet && t && <Sheet title={`Send ${t.short} to`} onClose={() => setSheet(false)}><div className="phone-action-popover grid gap-px p-1.5"><SendTargets ws={ws} t={t} done={() => setSheet(false)} /></div></Sheet>}
      {q.isPending ? <Loading what="task" /> : q.error ? <ErrorState error={q.error} /> : !t ? <Empty icon="check" fill>This task does not exist in this workspace.</Empty> : <TaskBody key={t.id} ws={ws} t={t} editing={isEditing} onClose={() => setEditing(null)} />}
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

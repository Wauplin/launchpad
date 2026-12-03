// Routines: the strip of recent runs, the trigger form shared by bots and the Schedules page, a routine's
// details (state, runs, Run now, Pause, Edit, Delete) and the form that adds a routine to a bot.

import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { memo, useEffect, useState } from "react";
import { useHarnessName } from "@/components/HarnessMark";
import { Icon } from "@/components/Icon";
import { toast, toastError } from "@/components/Toast";
import { Choice, Choices, ConfirmButton, MenuSection, MoreMenu, StatusBadge } from "@/components/ui";
import { MenuItem } from "@/components/Popover";
import { AutoArchiveField, CronFields, DEFAULT_CRON, conditionSummary } from "@/features/launch/CronSelector";
import type { Bot } from "@/gen/Bot";
import type { CronAgent } from "@/gen/CronAgent";
import type { CronCondition } from "@/gen/CronCondition";
import type { FailureKind } from "@/gen/FailureKind";
import type { HarnessKind } from "@/gen/HarnessKind";
import type { Preview } from "@/gen/Preview";
import type { RoutineRun } from "@/gen/RoutineRun";
import type { Session } from "@/gen/Session";
import type { Trigger } from "@/gen/Trigger";
import { api } from "@/lib/api";
import { ago, when } from "@/lib/format";
import { useChannelName, useChannels } from "@/lib/channels";
import { useProjects } from "@/lib/queries";
import { checkSummary } from "@/lib/oracles";
import type { Gate } from "@/gen/Gate";
import { GateFields, gateProblem, gateSummary } from "./Oracles";
import { EVENT_RUNS_PER_HOUR, FAILURE_EVENTS, OUTCOME, OUTCOME_CLASS, browserZone, cronTitle, lastSuccess, routineState, triggerSummary } from "@/lib/routines";

export type RoutineDraft = { trigger: Trigger; schedule: string; conditions: CronCondition[]; auto_archive?: boolean; gate?: Gate | null };

const TONE = { ok: "done", quiet: "idle", bad: "failed", work: "running" } as const;

/** The last runs as small squares, oldest first: report, no update, skipped, failed. */
export const RunStrip = memo(function RunStrip({ history, count = 14 }: { history: RoutineRun[]; count?: number }) {
  const runs = history.slice(-count);
  if (!runs.length) return <span className="text-[11px] text-ink-3">No run yet</span>;
  return <span className="flex items-center gap-1" aria-label="Recent runs">
    {runs.map((r) => <span key={`${r.at}-${r.cause}`} className={`size-[9px] rounded-xs ${OUTCOME_CLASS[r.outcome]}`} title={`${when(r.at)} · ${OUTCOME[r.outcome].label}${r.detail ? `: ${r.detail}` : ""} · ${r.cause}`} />)}
  </span>;
});

export function OutcomeBadge({ run }: { run: RoutineRun }) {
  const o = OUTCOME[run.outcome];
  return <StatusBadge tone={TONE[o.tone]} label={o.label} />;
}

/** When a routine runs: a schedule, another agent's turn, a failure or (a bot's routine) a channel
 * message, and its conditions. */
export function TriggerFields({ draft, harness, workspaceId, inThread, botId, onChange, onValidityChange }: { draft: RoutineDraft; harness: HarnessKind | null; workspaceId: string | null; inThread: boolean; botId?: string | null; onChange: (d: RoutineDraft) => void; onValidityChange: (valid: boolean) => void }) {
  const projects = useProjects().data ?? [];
  // The bot's channels and DMs (channels first, each by name): a channel routine reads them, so the bot is a member.
  const channels = (useChannels().data ?? []).filter((c) => c.workspace_id === workspaceId && !c.archived && !!botId && c.members.some((m) => m.bot_id === botId)).sort((a, b) => a.kind.localeCompare(b.kind));
  const channelName = useChannelName();
  const folders = projects.filter((p) => p.workspace_id === workspaceId && !p.is_temp).sort((a, b) => a.name.localeCompare(b.name));
  const [fieldsValid, setFieldsValid] = useState(true);
  const t = draft.trigger;
  // A member the channel itself wakes (mode all or mentions): the routine skips the messages delivered to it.
  const picked = t.kind === "channel" ? channels.find((c) => c.id === t.channel) : undefined;
  const member = picked?.members.find((m) => m.bot_id === botId);
  const direct = member?.mode === "all" || member?.mode === "mentions";
  const valid = fieldsValid && (t.kind !== "failure" || t.events.length > 0) && (t.kind !== "channel" || !!t.channel) && (t.kind !== "schedule" || !gateProblem(draft.gate));
  useEffect(() => onValidityChange(valid), [valid, onValidityChange]);
  const kind = (k: Trigger["kind"]) => onChange({ ...draft, trigger: k === "schedule" ? { kind: "schedule" } : k === "failure" ? { kind: "failure", events: ["any"] } : k === "channel" ? { kind: "channel", channel: channels[0]?.id ?? "", mentions_only: false } : { kind: "session_done", folder: null, include_bots: false }, schedule: draft.schedule || DEFAULT_CRON.schedule, gate: k === "schedule" ? draft.gate : null });
  const toggleFailure = (e: FailureKind) => t.kind === "failure" && onChange({ ...draft, trigger: { ...t, events: t.events.includes(e) ? t.events.filter((x) => x !== e) : [...t.events, e] } });
  // In a thread (a bot, Ask Launchpad), a run waits for the thread anyway: no "previous run" condition.
  const conditions = inThread ? draft.conditions.filter((c) => c.kind !== "previous_run_finished") : draft.conditions;
  return <div className="grid gap-2">
    <Choices label="When it runs">
      <Choice active={t.kind === "schedule"} onClick={() => kind("schedule")}>On a schedule</Choice>
      <Choice active={t.kind === "session_done"} onClick={() => kind("session_done")}>When an agent is done</Choice>
      <Choice active={t.kind === "failure"} onClick={() => kind("failure")}>When Launchpad fails</Choice>
      {(!!botId || t.kind === "channel") && <Choice active={t.kind === "channel"} onClick={() => kind("channel")}>New message in a channel</Choice>}
    </Choices>
    {t.kind === "channel" && <div className="grid gap-2">
      <label className="grid gap-1 text-[12px] font-semibold text-ink-2">Channel
        <select className="field-input font-normal" value={t.channel} onChange={(e) => onChange({ ...draft, trigger: { ...t, channel: e.target.value } })}>
          {!t.channel && <option value="">Pick a channel</option>}
          {channels.map((c) => <option key={c.id} value={c.id}>{c.title}</option>)}
          {t.channel && !channels.some((c) => c.id === t.channel) && <option value={t.channel}>{channelName(t.channel)}</option>}
        </select>
      </label>
      {!channels.length && <p role="alert" className="m-0 text-[12px] text-gh-closed">This bot is a member of no channel yet: add it in a channel's Members first.</p>}
      <label className="flex min-h-7 w-fit cursor-pointer items-center gap-1.5 text-[13px] text-ink-2 select-none" title="Off: every new message of the others starts a run">
        <input type="checkbox" checked={!!t.mentions_only} onChange={(e) => onChange({ ...draft, trigger: { ...t, mentions_only: e.target.checked } })} className="accent-teal" />Only when a message mentions {member?.name ?? "the bot"}
      </label>
      {picked && member && direct && <p className="m-0 text-[12px] text-ink-3">Messages the channel already delivered to {member.name} don't start this routine.</p>}
      <p className="m-0 text-[12px] text-ink-3">Launchpad checks every 30 seconds. New messages found in one check start one run that names them; the bot's own messages never start it, and a routine started by events runs at most {EVENT_RUNS_PER_HOUR} times an hour.</p>
    </div>}
    {t.kind === "failure" && <div className="grid gap-2">
      <div className="grid gap-1"><span className="text-[12px] font-semibold text-ink-2">Failures</span>
        <Choices label="Failures">{FAILURE_EVENTS.map((e) => <Choice key={e.id} active={t.events.includes(e.id)} onClick={() => toggleFailure(e.id)}>{e.label}</Choice>)}</Choices>
        {!t.events.length && <p role="alert" className="m-0 text-[12px] text-gh-closed">Pick at least one kind of failure.</p>}
      </div>
      <p className="m-0 text-[12px] text-ink-3">Launchpad checks every 30 seconds for failures in this workspace, plus runners, Home restarts and Burst jobs. New failures found in one check start one run with their ids and reasons. A routine never runs for its own runs or its bot's sessions.</p>
    </div>}
    {t.kind === "session_done" && <div className="grid gap-2">
      <label className="grid gap-1 text-[12px] font-semibold text-ink-2">Folder
        <select className="field-input font-normal" value={t.folder ?? ""} onChange={(e) => onChange({ ...draft, trigger: { ...t, folder: e.target.value || null } })}>
          <option value="">Any folder of the workspace</option>
          {folders.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
        </select>
      </label>
      <label className="flex min-h-7 w-fit cursor-pointer items-center gap-1.5 text-[13px] text-ink-2 select-none" data-tour="routines.include-bots" title="Off: a bot's answers never start this routine, so two bots cannot wake each other in a loop">
        <input type="checkbox" checked={!!t.include_bots} onChange={(e) => onChange({ ...draft, trigger: { ...t, include_bots: e.target.checked } })} className="accent-teal" />Bots' answers count too
      </label>
      <p className="m-0 text-[12px] text-ink-3">Each time another agent finishes a turn (Done) there, a run starts with a reference to that agent's trace. Runs of routines never start other routines, and a routine started by events runs at most {EVENT_RUNS_PER_HOUR} times an hour.</p>
    </div>}
    {t.kind === "schedule" && <GateFields workspace={workspaceId} gate={draft.gate ?? null} onChange={(gate) => onChange({ ...draft, gate })} />}
    <CronFields draft={{ schedule: draft.schedule, conditions }} harness={harness} schedule={t.kind === "schedule"} previousRun={!inThread} onChange={(c) => onChange({ ...draft, schedule: c.schedule, conditions: c.conditions })} onValidityChange={setFieldsValid} />
    <AutoArchiveField checked={!!draft.auto_archive} thread={inThread} onChange={(auto_archive) => onChange({ ...draft, auto_archive })} />
  </div>;
}

/** A routine's state, recent runs, actions and history. Used in the Schedules page and on a bot's page. */
export function RoutineDetails({ cron, bot, onOpen, onDeleted, onEditFile }: { cron: CronAgent; bot?: Bot | null; onOpen: (sessionId: string) => void; onDeleted?: () => void; onEditFile?: () => void }) {
  const qc = useQueryClient();
  const harnessName = useHarnessName();
  const projects = useProjects().data ?? [];
  const [busy, setBusy] = useState(false);
  const [edit, setEdit] = useState<(RoutineDraft & { title: string; instructions: string; profile: string; model: string; effort: string }) | null>(null);
  const [editValid, setEditValid] = useState(true);
  const inThread = !!cron.bot_id;
  const channelName = useChannelName();
  const preview = useQuery({ queryKey: ["cron-preview", cron.id], queryFn: () => api.post<Preview>("/api/launch/preview", cron.spec), enabled: !inThread });
  const projectId = cron.spec.target.kind === "project" || cron.spec.target.kind === "predraft" ? cron.spec.target.project_id : null;
  const folder = projects.find((p) => p.id === projectId)?.name;
  const success = lastSuccess(cron);
  const act = async (f: () => Promise<void>) => {
    setBusy(true);
    try { await f(); await qc.invalidateQueries({ queryKey: ["crons"] }); } catch (e) { toastError(e); } finally { setBusy(false); }
  };
  const save = () => act(async () => {
    if (!edit) return;
    await api.patch(`/api/launch/crons/${cron.id}`, { title: edit.title, trigger: edit.trigger, schedule: edit.schedule, conditions: edit.conditions, auto_archive: !!edit.auto_archive, time_zone: browserZone(), gate: edit.trigger.kind === "schedule" ? edit.gate ?? null : null, ...(cron.bot_id ? { instructions: edit.instructions, profile: edit.profile.trim() || null, model: edit.model.trim() || null, effort: edit.effort.trim() || null } : {}) });
    setEdit(null);
    toast("Routine saved");
  });
  const where = cron.bot_id ? <>Each run starts a new chat with {bot ? <Link to="/bots/$id" params={{ id: bot.id }}>{bot.settings.name}</Link> : "its bot"}</> : <>Starts a new agent · {cron.spec.harness ? harnessName(cron.spec.harness) : "Agent"} · {folder ?? "a temporary folder"}</>;
  return <div className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-3 text-[13px]">
    <div className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-2 rounded-card border border-line bg-chrome p-3">
      {edit ? <>
        <label className="grid gap-1 text-[12px] font-semibold text-ink-2">Name<input className="field-input font-normal" value={edit.title} maxLength={80} onChange={(e) => setEdit({ ...edit, title: e.target.value })} /></label>
        {cron.bot_id && <label className="grid gap-1 text-[12px] font-semibold text-ink-2">What it does at each run<textarea className="field-input min-h-[90px] py-1.5 font-normal leading-5" value={edit.instructions} onChange={(e) => setEdit({ ...edit, instructions: e.target.value })} /></label>}
        {cron.bot_id && <div className="grid gap-1 text-[12px] font-semibold text-ink-2">Runs on (optional: empty keeps the bot's)
          <div className="grid grid-cols-3 gap-2">
            <input className="field-input font-normal" aria-label="Profile" placeholder="Profile" value={edit.profile} onChange={(e) => setEdit({ ...edit, profile: e.target.value })} />
            <input className="field-input font-normal" aria-label="Model" placeholder="Model" value={edit.model} onChange={(e) => setEdit({ ...edit, model: e.target.value })} />
            <input className="field-input font-normal" aria-label="Effort" placeholder="Effort" value={edit.effort} onChange={(e) => setEdit({ ...edit, effort: e.target.value })} />
          </div>
        </div>}
        <TriggerFields draft={edit} harness={cron.spec.harness} workspaceId={cron.spec.workspace_id} inThread={inThread} botId={cron.bot_id} onChange={(d) => setEdit({ ...edit, ...d })} onValidityChange={setEditValid} />
        <div className="flex justify-end gap-2">
          <button className="btn btn-sm btn-ghost" disabled={busy} onClick={() => setEdit(null)}>Cancel</button>
          <button className="btn btn-sm btn-primary" disabled={busy || !editValid || !edit.title.trim() || (!!cron.bot_id && !edit.instructions.trim())} onClick={() => void save()}>Save</button>
        </div>
      </> : <>
        <div className="flex flex-wrap items-center gap-2">
          <b>{routineState(cron, bot?.settings.name)}</b>
          <span className="ml-auto"><RunStrip history={cron.history} /></span>
        </div>
        {cron.file_error && <p className="m-0 rounded-control bg-attn-soft px-2 py-1 text-[12px] text-attn">{cron.file} cannot be used: {cron.file_error}. The routine keeps its last good definition{onEditFile ? "; fix it with Edit as file" : ""}.</p>}
        <p className="m-0 text-ink-2" title={cronTitle(cron)}>{triggerSummary(cron, (id) => projects.find((p) => p.id === id)?.name ?? "a removed folder", channelName, bot?.settings.name)}</p>
        {cron.gate && <p className="m-0 text-[12px] text-ink-2"><Link to="/schedules" search={{ tab: "oracles", oracle: cron.gate.oracle }}>{gateSummary(cron.gate)}</Link>{cron.gate.params && Object.keys(cron.gate.params).length > 0 ? <span className="text-ink-3"> · {Object.entries(cron.gate.params).map(([k, v]) => `${k} = ${String(v)}`).join(" · ")}</span> : null}</p>}
        <p className="m-0 text-[12px] text-ink-3">{where}{cron.run_as ? ` · runs on ${[cron.run_as.profile, cron.run_as.model, cron.run_as.effort].filter(Boolean).join(" · ")}` : ""}</p>
        {cron.auto_archive && <p className="m-0 text-[12px] text-ink-3">Archives each run {inThread ? "chat " : ""}that ends Done with nothing waiting.</p>}
        {cron.conditions.length > 0 && <ul className="m-0 list-disc pl-5 text-[12px] text-ink-2">{cron.conditions.map((c, i) => <li key={i}>{conditionSummary(c, cron.spec.harness, harnessName)}</li>)}</ul>}
        <p className="m-0 text-[12px] text-ink-3">{success ? `Last successful run ${ago(success.at)} (${success.outcome === "report" ? "report" : "nothing to report"}).` : "No successful run yet."}{cron.last_outcome && !cron.last_outcome.startsWith("Report") && !cron.last_outcome.startsWith("No update") ? ` Last: ${cron.last_outcome}.` : ""}{cron.waiting ? ` Due, waiting: ${cron.waiting}.` : ""}</p>
        <div className="flex flex-wrap items-center gap-2">
          <button className="btn btn-sm btn-primary" disabled={busy} title="Starts a run now, whatever the trigger and the conditions" onClick={() => void act(async () => { onOpen((await api.post<Session>(`/api/launch/crons/${cron.id}/run`)).id); })}><Icon name="play" size={12} />Run now</button>
          <button className="btn btn-sm" disabled={busy} onClick={() => setEdit({ trigger: cron.trigger, schedule: cron.schedule, conditions: cron.conditions, auto_archive: cron.auto_archive, gate: cron.gate ?? null, title: cron.title, instructions: cron.spec.text, profile: cron.run_as?.profile ?? "", model: cron.run_as?.model ?? "", effort: cron.run_as?.effort ?? "" })}><Icon name="pencil" size={12} />Edit</button>
          <MoreMenu label={`More actions for ${cron.title}`} width={280}>{(close) => <>
            <MenuItem icon={<Icon name={cron.paused ? "play" : "stop"} size={14} />} label={cron.paused ? "Resume" : "Pause"} detail={cron.bot_paused ? "Resume the bot to resume its routines" : cron.paused ? "Runs start again from the next trigger" : "No run starts until you resume it"} disabled={busy || cron.bot_paused} onClick={() => { close(); void act(async () => { await api.patch(`/api/launch/crons/${cron.id}`, { paused: !cron.paused }); }); }} />
            {onEditFile && <MenuItem icon={<Icon name="file" size={14} />} label="Edit as file" detail={cron.file ?? undefined} onClick={() => { close(); onEditFile(); }} />}
            <MenuSection><ConfirmButton icon="trash" consequence={`Delete the routine “${cron.title}”${cron.file ? ` and its file ${cron.file}` : ""}? Its past runs stay in Agents.`} confirmLabel="Delete routine" onConfirm={() => { close(); return act(async () => { await api.delete(`/api/launch/crons/${cron.id}`); onDeleted?.(); }); }}>Delete</ConfirmButton></MenuSection>
          </>}</MoreMenu>
        </div>
      </>}
    </div>
    {cron.bot_id && !edit && <div className="grid gap-1"><b className="text-[12px] text-ink-2">What it does at each run</b><p className="m-0 rounded-control bg-sunk px-3 py-2 text-[12px] break-words whitespace-pre-wrap text-ink-2">{cron.spec.text}</p></div>}
    <div className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-1">
      <b className="text-[12px] text-ink-2">Runs ({cron.history.length})</b>
      {cron.history.length ? [...cron.history].reverse().map((r) => <button key={`${r.at}-${r.cause}`} disabled={!r.session_id} onClick={() => r.session_id && onOpen(r.session_id)} className="grid min-w-0 gap-0.5 rounded-control border border-line px-2 py-1.5 text-left text-[12px] hover:bg-chrome disabled:cursor-default disabled:hover:bg-transparent">
        <span className="flex min-w-0 items-center gap-2"><span className="min-w-0 flex-1 truncate" title={r.cause}>{when(r.at)} · {r.cause}</span><OutcomeBadge run={r} /></span>
        {r.outcome === "checked" ? <span className="text-ink-3">{checkSummary(r)}</span> : (r.detail || r.archived || r.check) && <span className="text-ink-3">{[r.detail, r.check && `${r.check.oracle}: ${r.check.outcome ?? "no answer"}${r.check.summary ? ` · ${r.check.summary}` : ""}`, r.archived && "Archived automatically"].filter(Boolean).join(" · ")}</span>}
      </button>) : <p className="m-0 text-[12px] text-ink-3">No run yet. Quiet runs show here as No update; they never notify you.</p>}
    </div>
    {!inThread && <div><b className="text-[12px] text-ink-2">Prompt of each run</b><pre className="mt-2 rounded-card border border-line p-3 text-[12px] whitespace-pre-wrap">{preview.data?.prompt ?? (preview.isError ? "Folder context is unavailable. Delete this routine and create it again with another folder." : "Loading…")}</pre></div>}
  </div>;
}

/** Ready-made routines for a bot, from its folder. Each fills the form; nothing is saved until Add routine. */
export function routineTemplates(): { label: string; title: string; instructions: string; draft: RoutineDraft }[] {
  const cond = DEFAULT_CRON.conditions.filter((c) => c.kind === "quota_left");
  return [
    { label: "Daily check", title: "Daily check", instructions: "Look at what changed in your folder and in the knowledge base since your last run. Report only what needs my attention, in a few lines.", draft: { trigger: { kind: "schedule" }, schedule: DEFAULT_CRON.schedule, conditions: cond } },
    { label: "After each agent", title: "Review finished work", instructions: "Read what the agent below did. If something looks wrong or unfinished, report it with the file and line. Otherwise reply no_update.", draft: { trigger: { kind: "session_done", folder: null, include_bots: false }, schedule: "", conditions: cond } },
    { label: BRIEF_TITLE, title: BRIEF_TITLE, instructions: BRIEF, draft: { trigger: { kind: "schedule" }, schedule: "30 8 * * 1-5", conditions: cond } },
  ];
}

/** The morning brief: a routine of a bot that has the Launchpad CLI, weekdays at 8:30 (edit it after). */
export const BRIEF_TITLE = "Morning brief";
export const BRIEF = "Write my morning brief for this workspace. Read what changed since your previous brief: agents that need me or finished, Local PRs and suggestions waiting for my click, routine reports, and the quota. Start with what needs me (at most five items, each with its link and one next action), then one line about what was handled. Keep it short. If nothing changed, reply no_update.";

/** Adds a routine to a bot: a name, what it does, and when. */
export function NewRoutine({ bot, harness, onDone }: { bot: Bot; harness: HarnessKind | null; onDone: () => void }) {
  const name = bot.settings.name;
  const ws = bot.workspace_id;
  const qc = useQueryClient();
  const [title, setTitle] = useState("");
  const [instructions, setInstructions] = useState("");
  const [draft, setDraft] = useState<RoutineDraft>({ trigger: { kind: "schedule" }, schedule: DEFAULT_CRON.schedule, conditions: DEFAULT_CRON.conditions.filter((c) => c.kind === "quota_left") });
  const [valid, setValid] = useState(true);
  const [busy, setBusy] = useState(false);
  const add = async () => {
    setBusy(true);
    try {
      const { gate, ...rest } = draft;
      await api.post<CronAgent>(`/api/bots/${bot.id}/routines`, { title: title.trim(), instructions: instructions.trim(), ...rest, ...(gate && rest.trigger.kind === "schedule" ? { gate } : {}), time_zone: browserZone() });
      await qc.invalidateQueries({ queryKey: ["crons"] });
      toast(`Routine added to ${name}`);
      onDone();
    } catch (e) { toastError(e); } finally { setBusy(false); }
  };
  return <div className="grid gap-2 rounded-card border border-line bg-paper p-3" data-tour="bots.routine-form">
    {!title && !instructions && <div className="flex flex-wrap items-center gap-1.5 text-[12px] text-ink-3">Start from
      {routineTemplates().map((t) => <button key={t.label} className="btn btn-sm" onClick={() => { setTitle(t.title); setInstructions(t.instructions); setDraft(t.draft); }}>{t.label}</button>)}
    </div>}
    <label className="grid gap-1 text-[12px] font-semibold text-ink-2">Name<input className="field-input font-normal" maxLength={80} value={title} placeholder="Morning check" onChange={(e) => setTitle(e.target.value)} /></label>
    <label className="grid gap-1 text-[12px] font-semibold text-ink-2">What it does at each run
      <textarea className="field-input min-h-[76px] py-1.5 font-normal leading-5" value={instructions} placeholder="For example: “Check the open issues labeled bug and tell me about new ones.”" onChange={(e) => setInstructions(e.target.value)} />
      <span className="font-normal text-ink-3">Sent to {name}'s thread at each run. It reports, or replies no_update when there is nothing to say: then you get no notification.</span>
    </label>
    <TriggerFields draft={draft} harness={harness} workspaceId={ws} inThread botId={bot.id} onChange={setDraft} onValidityChange={setValid} />
    <div className="flex justify-end gap-2">
      <button className="btn btn-sm btn-ghost" onClick={onDone}>Cancel</button>
      <button className="btn btn-sm btn-primary" disabled={busy || !valid || !title.trim() || !instructions.trim()} onClick={() => void add()}><Icon name="plus" size={12} />Add routine</button>
    </div>
  </div>;
}

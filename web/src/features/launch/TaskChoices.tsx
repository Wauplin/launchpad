// Add context → Task…: a task of the workspace's shared todo list, as a Launchpad reference (`lp:task/T-12`) the
// agent reads with `launchpad ref read`, like a chat. Open tasks first (newest first), then done ones; searches the
// title and the short ID.

import { useMemo, useState } from "react";
import type { LpRef } from "@/gen/LpRef";
import { Icon } from "@/components/Icon";
import { MenuItem } from "@/components/Popover";
import { taskRef, useTasks } from "@/lib/tasks";
import { useScope } from "@/lib/workspace";
import { matchScore } from "./ProjectPicker";

export function TaskChoices({ onPick, close }: { onPick: (r: LpRef) => void; close: () => void }) {
  const [q, setQ] = useState("");
  const tasks = useTasks(useScope().workspace.id);
  const rows = useMemo(() => (tasks.data?.tasks ?? []).filter((t) => matchScore(`${t.title} ${t.short}`, q.toLowerCase()) !== null).slice(0, 40), [tasks.data, q]);
  return <div className="grid gap-1">
    <input autoFocus className="field-input" placeholder="Search tasks" value={q} onChange={(e) => setQ(e.target.value)} />
    <div className="max-h-72 overflow-y-auto">
      {tasks.isPending && <div className="p-2 text-[12px] text-ink-3">Loading…</div>}
      {!tasks.isPending && !rows.length && <div className="p-2 text-[12px] text-ink-3">No task.</div>}
      {rows.map((t) => <MenuItem key={t.id} icon={<Icon name="check" size={12} />} label={<span className={`block truncate ${t.done ? "text-ink-3 line-through" : ""}`}>{t.title}</span>}
        detail={`${t.short}${t.done ? " · Done" : ""}`}
        onClick={() => { onPick(taskRef(t)); close(); }} />)}
    </div>
  </div>;
}

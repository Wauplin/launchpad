// Tasks of the window's workspace (`launchpad_automation::tasks` on Home): the list and one task. Writes are actions
// of the action list (`task.*`), run with `runAction`; Home's `tasks` bus event refreshes both queries.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "@/lib/api";
import { runAction } from "@/lib/actions";
import type { Task } from "@/gen/Task";
import type { TaskDetail } from "@/gen/TaskDetail";
import type { TaskList } from "@/gen/TaskList";
import type { TaskWrite } from "@/gen/TaskWrite";

export type { Task, TaskDetail, TaskList, TaskWrite };

const base = (ws: string) => `/api/tasks/${encodeURIComponent(ws)}`;

/** Open tasks and those closed in the last 90 days (`state: "all"` for every one). */
export const useTasks = (ws: string | null | undefined, state?: "all") => useQuery({
  queryKey: ["tasks", ws, state ?? "listed"],
  queryFn: () => api.get<TaskList>(`${base(ws!)}${state ? `?state=${state}` : ""}`),
  enabled: !!ws,
  staleTime: 15_000,
});

export const useTask = (ws: string | null | undefined, id: string | undefined) => useQuery({
  queryKey: ["task", ws, id],
  queryFn: () => api.get<TaskDetail>(`${base(ws!)}/${encodeURIComponent(id!)}`),
  enabled: !!ws && !!id,
});

/** The list groups, in reading order: whose move it is first; the folded ones last. */
export const GROUPS: { id: string; label: string; folded?: boolean }[] = [
  { id: "you", label: "Waiting on you" },
  { id: "bot", label: "Waiting on a bot" },
  { id: "unset", label: "Not sorted" },
  { id: "others", label: "Waiting on others", folded: true },
  { id: "parked", label: "Parked", folded: true },
  { id: "long_running", label: "Long-running", folded: true },
  { id: "done", label: "Done", folded: true },
  { id: "dropped", label: "Dropped", folded: true },
];

/** `1/2` for the done-when lines of a task, or "". */
export const doneCount = (t: Task) => t.done_when.length ? `${t.done_when.filter((l) => l.done).length}/${t.done_when.length}` : "";

export function useTaskMutations(ws: string) {
  const qc = useQueryClient();
  const refresh = () => Promise.all([qc.invalidateQueries({ queryKey: ["tasks", ws] }), qc.invalidateQueries({ queryKey: ["task", ws] })]);
  const params = (task: string) => ({ workspace: ws, task });
  return {
    refresh,
    create: async (title: string, origin: string) => { const w = await runAction<TaskWrite>("task.upsert", { workspace: ws }, { title, ...(origin.trim() ? { origin: origin.trim() } : {}) }); await refresh(); return w; },
    set: async (task: string, body: Record<string, unknown>) => { const w = await runAction<TaskWrite>("task.set", params(task), body); await refresh(); return w; },
    event: async (task: string, body: Record<string, unknown>) => { const w = await runAction<TaskWrite>("task.event", params(task), body); await refresh(); return w; },
    addResource: async (task: string, url: string, role: string) => { const w = await runAction<TaskWrite>("task.resource-add", params(task), { url, role }); await refresh(); return w; },
    removeResource: async (task: string, url: string) => { const w = await runAction<TaskWrite>("task.resource-rm", params(task), { url }); await refresh(); return w; },
    ask: async (task: string, text: string) => runAction<{ session_id: string; bot_id: string; thread: string | null }>("task.ask", params(task), { text }),
  };
}

/** Pure: an `<input type="date">` value of a Unix-millisecond time (UTC day), or "". */
export const dateValue = (ms: number | null | undefined) => ms ? new Date(ms).toISOString().slice(0, 10) : "";

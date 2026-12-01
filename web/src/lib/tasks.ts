// The workspace's shared todo list (`launchpad_automation::tasks` on Home): the list and one task. Writes are actions
// of the action list (`task.*`), run with `runAction`; Home's `tasks` bus event refreshes both queries.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useMemo } from "react";
import { api } from "@/lib/api";
import { runAction } from "@/lib/actions";
import type { Task } from "@/gen/Task";
import type { TaskList } from "@/gen/TaskList";
import type { TaskWrite } from "@/gen/TaskWrite";

export type { Task, TaskList, TaskWrite };

const base = (ws: string) => `/api/tasks/${encodeURIComponent(ws)}`;

/** Open tasks first (newest first), then done ones. */
export const useTasks = (ws: string | null | undefined) => useQuery({
  queryKey: ["tasks", ws],
  queryFn: () => api.get<TaskList>(base(ws!)),
  enabled: !!ws,
  staleTime: 15_000,
});

export const useTask = (ws: string | null | undefined, id: string | undefined) => useQuery({
  queryKey: ["task", ws, id],
  queryFn: () => api.get<Task>(`${base(ws!)}/${encodeURIComponent(id!)}`),
  enabled: !!ws && !!id,
});

/** Pure: a link as the list shows it: without its scheme and a trailing slash. */
export const linkLabel = (url: string) => url.replace(/^https?:\/\/(www\.)?/, "").replace(/\/$/, "");

export function useTaskMutations(ws: string) {
  const qc = useQueryClient();
  return useMemo(() => {
    const refresh = () => Promise.all([qc.invalidateQueries({ queryKey: ["tasks", ws] }), qc.invalidateQueries({ queryKey: ["task", ws] })]);
    const params = (task: string) => ({ workspace: ws, task });
    const write = async (p: Promise<TaskWrite>) => { const w = await p; await refresh(); return w; };
    return {
      refresh,
      get: (task: string) => api.get<Task>(`${base(ws)}/${encodeURIComponent(task)}`),
      create: (title: string) => write(runAction<TaskWrite>("task.add", { workspace: ws }, { title })),
      set: (task: string, body: Record<string, unknown>) => write(runAction<TaskWrite>("task.set", params(task), body)),
      addLink: (task: string, url: string) => write(runAction<TaskWrite>("task.link-add", params(task), { url })),
      removeLink: (task: string, url: string) => write(runAction<TaskWrite>("task.link-rm", params(task), { url })),
    };
  }, [qc, ws]);
}

/** A task as a Launchpad reference (`lp:task/T-12`): context of a launch or a message, read with `launchpad ref read`. */
export const taskRef = (t: Pick<Task, "short" | "title">) => ({ kind: "task" as const, id: t.short, title: t.title });

// Tasks in the demo (Home: `launchpad_automation::tasks`): the workspace's shared todo list and the owner's writes
// (add, edit, done and reopen, links, delete).
import { clock, DemoError, publish, route } from "../daemon";
import { world } from "../world";
import { WS } from "../world/ids";
import type { Task } from "@/gen/Task";
import type { TaskLink } from "@/gen/TaskLink";

let tasks: Task[] | null = null;
const seqs = new Map<string, number>();

function link(url: string, minutes = 0): TaskLink {
  const gh = /github\.com\/([^/]+)\/([^/]+)\/(pull|issues)\/(\d+)/.exec(url);
  return { url, key: gh ? `github:${gh[1]}/${gh[2]}#${gh[4]}` : `url:${url.replace(/^https?:\/\//, "").replace(/\/$/, "")}`, at: clock.ago(minutes) };
}

function make(number: number, title: string, fields: Partial<Task> = {}): Task {
  return { id: `demo-task-${number}`, workspace_id: WS.acme, number, short: `T-${number}`, title, notes: "", done: false, created_at: clock.ago(60 * 24 * (10 - number)), updated_at: clock.ago(30), done_at: null, links: [], ...fields };
}

function all(): Task[] {
  if (tasks && world) return tasks;
  tasks = [
    make(4, "Tell the storefront thread that the cart redesign shipped", {
      notes: "The flag is on for everyone since this morning. Reply in the thread where it was asked:\n- say it is live\n- link the release notes once they are out",
      links: [link("https://github.com/acme-labs/storefront/pull/112", 60 * 30), link("https://github.com/acme-labs/storefront/issues/98", 60 * 24 * 5)],
    }),
    make(3, "Release billing-api 2.4 with the new invoices endpoint", { notes: "Changelog drafted, waiting for CI on main." }),
    make(2, "Read the webhooks retries docs draft"),
    make(1, "Send the checkout latency numbers", { done: true, done_at: clock.ago(60 * 20) }),
  ];
  return tasks;
}

function find(ws: string, id: string): Task {
  const n = Number(id.replace(/^T-?/i, ""));
  const t = all().find((x) => x.workspace_id === ws && (x.number === n || x.id === id));
  if (!t) throw new DemoError(404, `no task ${id} in this workspace`);
  return t;
}

const changed = (t: Task) => { t.updated_at = Date.now(); publish("tasks", "changed", { workspace_id: t.workspace_id, id: t.id }); };
const write = (t: Task, result = "updated") => ({ result, task: t });
const order = (a: Task, b: Task) => Number(a.done) - Number(b.done) || (a.done ? (b.done_at ?? 0) - (a.done_at ?? 0) : b.created_at - a.created_at) || b.number - a.number;

route("GET", "/api/tasks/:ws", ({ params }) => ({ tasks: all().filter((t) => t.workspace_id === params.ws).sort(order) }));
route("GET", "/api/tasks/:ws/:task", ({ params }) => find(params.ws, params.task));
route("POST", "/api/tasks/:ws", ({ params, body }) => {
  const title = String(body.title ?? "").trim();
  if (!title) throw new DemoError(400, "the title is empty");
  const number = Math.max(seqs.get(params.ws) ?? 0, ...all().filter((t) => t.workspace_id === params.ws).map((t) => t.number)) + 1;
  seqs.set(params.ws, number);
  const t = make(number, title, { workspace_id: params.ws, created_at: Date.now(), updated_at: Date.now(), notes: String(body.notes ?? "") });
  all().push(t);
  changed(t);
  return write(t, "created");
});
route("PATCH", "/api/tasks/:ws/:task", ({ params, body }) => {
  const t = find(params.ws, params.task);
  if (typeof body.title === "string" && body.title.trim()) t.title = body.title.trim();
  if (typeof body.notes === "string") {
    if (typeof body.notes_base === "string" && body.notes_base.trimEnd() !== t.notes.trimEnd()) throw new DemoError(400, `the notes of ${t.short} changed meanwhile: read them again`);
    t.notes = body.notes.trimEnd();
  }
  if (typeof body.append === "string" && body.append.trim()) t.notes = t.notes ? `${t.notes.trimEnd()}\n${body.append.trim()}` : body.append.trim();
  if (typeof body.done === "boolean" && body.done !== t.done) { t.done = body.done; t.done_at = body.done ? Date.now() : null; }
  changed(t);
  return write(t);
});
route("DELETE", "/api/tasks/:ws/:task", ({ params }) => {
  const t = find(params.ws, params.task);
  tasks = all().filter((x) => x !== t);
  publish("tasks", "changed", { workspace_id: t.workspace_id, id: t.id });
  return write(t, "deleted");
});
route("POST", "/api/tasks/:ws/:task/links", ({ params, body }) => {
  const t = find(params.ws, params.task);
  const url = String(body.url ?? "").trim();
  if (!/^(https?:\/\/|lp:)\S+$/.test(url)) throw new DemoError(400, `${JSON.stringify(url)} is not a link`);
  const l = link(url);
  if (t.links.some((x) => x.key === l.key)) return write(t, "unchanged");
  t.links.push(l);
  changed(t);
  return write(t);
});
route("POST", "/api/tasks/:ws/:task/links/remove", ({ params, body }) => { const t = find(params.ws, params.task); t.links = t.links.filter((l) => l.url !== body.url && l.key !== body.url); changed(t); return write(t); });

// Tasks in the demo (Home: `launchpad_automation::tasks`): the list grouped by whose move it is, one task, and the
// owner's writes (New task, edits, close and reopen, done-when lines, notes, links). Ask needs a running Home.
import { clock, DemoError, publish, route } from "../daemon";
import { world } from "../world";
import { BOT, RELEASE_BOT } from "../world/bots";
import { WS } from "../world/ids";
import type { Task } from "@/gen/Task";
import type { TaskActor } from "@/gen/TaskActor";
import type { TaskEvent } from "@/gen/TaskEvent";
import type { TaskResource } from "@/gen/TaskResource";

type DemoTask = Task & { events: TaskEvent[]; keys: string[] };
const YOU: TaskActor = { kind: "owner", id: null, name: "You", session_id: null };
const MAINTAINER: TaskActor = { kind: "bot", id: BOT, name: "Maintainer", session_id: null };
let tasks: DemoTask[] | null = null;
let seq = 1;

function groupOf(t: Task): string {
  if (t.state !== "open") return t.state;
  if (t.parked_until && t.parked_until > Date.now()) return "parked";
  if (t.long_running) return "long_running";
  return ["you", "bot", "others"].includes(t.waiting_on) ? t.waiting_on : "unset";
}

function resource(url: string, role: string, minutes: number): TaskResource {
  const gh = /github\.com\/([^/]+)\/([^/]+)\/(pull|issues)\/(\d+)/.exec(url);
  return { key: gh ? `github:${gh[1]}/${gh[2]}#${gh[4]}` : `url:${url.replace(/^https?:\/\//, "")}`, url, kind: gh ? (gh[3] === "pull" ? "github_pr" : "github_issue") : "web", role, title: null, added_by: MAINTAINER, at: clock.ago(minutes) };
}

function event(kind: string, text: string, minutes: number, by: TaskActor, link: string | null = null): TaskEvent {
  return { id: seq++, kind, link, text, happened_at: clock.ago(minutes), observed_at: clock.ago(minutes), by };
}

function make(number: number, fields: Partial<Task>, events: TaskEvent[], resources: TaskResource[]): DemoTask {
  const t: DemoTask = {
    id: `demo-task-${number}`, workspace_id: WS.acme, number, short: `T-${number}`, title: "", description: "", state: "open", waiting_on: "", waiting_bot: null, waiting_note: "",
    parked_until: null, long_running: false, area: "", assignee: BOT, followers: [], done_when: [], topic_id: null, merged_into: null, created_by: MAINTAINER,
    created_at: clock.ago(60 * 24 * 5), updated_at: clock.ago(30), verified_at: clock.ago(60 * 3), closed_at: null, group: "", resources, latest: null, events, keys: [], ...fields,
  };
  return t;
}

function all(): DemoTask[] {
  if (tasks && world) return tasks;
  tasks = [
    make(4, { title: "Ship the cart redesign behind a flag", waiting_on: "you", area: "storefront", done_when: [{ text: "PR merged", done: true, link: "https://github.com/acme-labs/storefront/pull/112" }, { text: "Thread told", done: false, link: null }] },
      [event("merged", "storefront#112 merged", 60 * 5, MAINTAINER, "https://github.com/acme-labs/storefront/pull/112"), event("opened", "storefront#112 opened as draft", 60 * 30, MAINTAINER, "https://github.com/acme-labs/storefront/pull/112"), event("state", "Opened", 60 * 24 * 5, MAINTAINER)],
      [resource("https://github.com/acme-labs/storefront/pull/112", "work", 60 * 30), resource("https://github.com/acme-labs/storefront/issues/98", "origin", 60 * 24 * 5)]),
    make(3, { title: "Release billing-api 2.4 with the new invoices endpoint", waiting_on: "bot", waiting_bot: RELEASE_BOT, assignee: RELEASE_BOT, area: "billing", done_when: [{ text: "Release published", done: false, link: null }] },
      [event("note", "Changelog drafted, waiting for CI on main", 45, { kind: "bot", id: RELEASE_BOT, name: "Release", session_id: null }), event("state", "Opened", 60 * 24 * 2, YOU)], []),
    make(2, { title: "Docs page for webhooks retries", waiting_on: "others", waiting_note: "the platform team's review", area: "docs" }, [event("state", "Opened", 60 * 24 * 4, YOU)], []),
    make(1, { title: "Recheck checkout latency after the CDN change", parked_until: clock.ago(-60 * 24 * 20), assignee: "owner" }, [event("state", "Opened", 60 * 24 * 9, YOU)], []),
  ];
  return tasks;
}

function find(ws: string, id: string): DemoTask {
  const n = Number(id.replace(/^T-?/i, ""));
  const t = all().find((x) => x.workspace_id === ws && (x.number === n || x.id === id));
  if (!t) throw new DemoError(404, `no task ${id} in this workspace`);
  return t;
}

const view = (t: DemoTask): Task => {
  const { events, keys: _keys, ...rest } = t;
  return { ...rest, group: groupOf(t), latest: events.find((e) => e.kind !== "edit" && e.kind !== "state") ?? null };
};
const changed = (t: DemoTask) => { t.updated_at = Date.now(); publish("tasks", "changed", { workspace_id: t.workspace_id, id: t.id }); };
const write = (t: DemoTask, result = "updated") => ({ result, task: view(t), kept: [], related: [] });

route("GET", "/api/tasks/:ws", ({ params }) => {
  const list = all().filter((t) => t.workspace_id === params.ws && !t.merged_into).sort((a, b) => b.number - a.number).map(view);
  return { tasks: list, coverage: params.ws === WS.acme ? [{ source: "github", at: clock.ago(40), partial: false, note: "", by: MAINTAINER }] : [], today: {} };
});
route("GET", "/api/tasks/:ws/:task", ({ params }) => {
  const t = find(params.ws, params.task);
  return { task: view(t), keys: t.keys, events: t.events, sessions: [], today: [], redirected_from: null };
});
route("POST", "/api/tasks/:ws", ({ params, body }) => {
  const title = String(body.title ?? "").trim();
  if (!title) throw new DemoError(400, "the title is empty");
  const number = Math.max(0, ...all().filter((t) => t.workspace_id === params.ws).map((t) => t.number)) + 1;
  const origin = String(body.origin ?? "").trim();
  const t = make(number, { workspace_id: params.ws, title, assignee: null, created_by: YOU, created_at: Date.now(), verified_at: null }, [event("state", "Opened", 0, YOU)], origin ? [{ ...resource(origin, "origin", 0), added_by: YOU }] : []);
  all().push(t);
  changed(t);
  return write(t, "created");
});
route("PATCH", "/api/tasks/:ws/:task", ({ params, body }) => {
  const t = find(params.ws, params.task);
  const notes: string[] = [];
  for (const k of ["title", "description", "waiting_note", "area"] as const) if (typeof body[k] === "string" && body[k] !== t[k]) { t[k] = body[k]; notes.push(`${k.replace("_", " ")} changed`); }
  if (typeof body.waiting_on === "string") { const w = body.waiting_on; if (["you", "others"].includes(w)) { t.waiting_on = w; t.waiting_bot = null; } else if (w === "none") { t.waiting_on = ""; t.waiting_bot = null; } else { t.waiting_on = "bot"; t.waiting_bot = w; } notes.push("Waiting on changed"); }
  if (typeof body.assignee === "string") { t.assignee = body.assignee === "none" ? null : body.assignee === "you" ? "owner" : body.assignee; notes.push("Assignee changed"); }
  if (typeof body.until === "string") { t.parked_until = body.until === "none" ? null : new Date(body.until).getTime(); notes.push(t.parked_until ? "Parked" : "Unparked"); }
  if (typeof body.long_running === "boolean") t.long_running = body.long_running;
  for (const l of body.add_line ?? []) t.done_when.push({ text: l, done: false, link: null });
  for (const i of body.tick ?? []) { const l = t.done_when[Number(i) - 1]; if (l) { l.done = true; notes.push(`Ticked: ${l.text}`); } }
  for (const i of body.untick ?? []) { const l = t.done_when[Number(i) - 1]; if (l) { l.done = false; notes.push(`Unticked: ${l.text}`); } }
  if (notes.length) t.events.unshift(event("edit", notes.join(" · "), 0, YOU));
  if (typeof body.state === "string" && body.state !== t.state) {
    t.events.unshift(event("state", `${t.state} → ${body.state}`, 0, YOU));
    t.state = body.state;
    t.closed_at = body.state === "open" ? null : Date.now();
  }
  changed(t);
  return write(t);
});
route("POST", "/api/tasks/:ws/:task/events", ({ params, body }) => { const t = find(params.ws, params.task); t.events.unshift(event(body.kind, body.text ?? body.link, 0, YOU, body.link ?? null)); changed(t); return write(t); });
route("POST", "/api/tasks/:ws/:task/resources", ({ params, body }) => { const t = find(params.ws, params.task); const r = { ...resource(body.url, body.role ?? "reference", 0), added_by: YOU }; if (!t.resources.some((x) => x.key === r.key)) t.resources.push(r); changed(t); return write(t); });
route("POST", "/api/tasks/:ws/:task/resources/remove", ({ params, body }) => { const t = find(params.ws, params.task); t.resources = t.resources.filter((r) => r.url !== body.url); changed(t); return write(t); });
route("POST", "/api/tasks/:ws/:task/ask", () => { throw new DemoError(400, "Ask needs a running Home: the demo's bots do not answer task questions"); });

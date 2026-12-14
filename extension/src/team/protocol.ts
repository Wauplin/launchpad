// Team notes protocol v1 (protocol/team-notes/v1/README.md): parsing, validation, paths, canonical form and the
// reduction of one item's records into its state. Standalone: no Chrome, network or storage code, so the extension's
// worker, its tests and any Node client share it. Home's own checks are the Rust module crates/github/src/team_protocol.rs;
// both run the fixtures of protocol/team-notes/v1/fixtures.

export const VERSION = 1;
export const MAX_BYTES = 65_536;
/** A difference between `at` and the bucket's `uploadedAt` above this is a clock warning. */
export const SKEW_MS = 5 * 60_000;

/** The class of a refused record, shared with the Rust validator and the fixtures. */
export type ErrorClass = "size" | "json" | "version" | "envelope" | "data" | "path";
export class ProtocolError extends Error {
  constructor(readonly code: ErrorClass, message: string) { super(message); }
}
const fail = (code: ErrorClass, message: string): never => { throw new ProtocolError(code, message); };

export type By = { hf: string; github: string; agent?: string };
export type Item = { repo: string; number: number; kind: "pr" | "issue" };
export type NoteData = { text: string; replyTo?: string; head?: string };
export type ReviewLine = { path: string; line: number; side: "LEFT" | "RIGHT"; body: string; startLine?: number };
export type PublicText = { kind: "comment"; body: string; replyTo?: string } | { kind: "review"; event: "COMMENT" | "APPROVE" | "REQUEST_CHANGES"; body: string; lines: ReviewLine[] };
export type Action =
  | { op: "close"; reason?: "completed" | "not-planned" }
  | { op: "reopen" | "ready" | "draft" | "update" | "ci" }
  | { op: "reviewers"; users: string[]; teams: string[] }
  | { op: "merge"; method: "squash" | "merge" | "rebase" };
export type SuggestData = { teamContext?: string; noteId?: string; supersedes?: string; head?: string; public?: PublicText; actions: Action[] };
export type AckData = { ids: string[] };
export type ResultData = { suggestion: string; step: "public" | "action:0"; url: string };

type Envelope<T extends string, D> = { v: 1; id: string; type: T; at: string; by: By; item: Item; data: D };
export type NoteRecord = Envelope<"note", NoteData>;
export type SuggestRecord = Envelope<"suggest", SuggestData>;
export type AckRecord = Envelope<"ack", AckData>;
export type ResultRecord = Envelope<"result", ResultData>;
export type TeamRecord = NoteRecord | SuggestRecord | AckRecord | ResultRecord;
export type RecordType = TeamRecord["type"];

const UUID4 = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
const AT = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/;
const HF = /^[A-Za-z0-9_-]{1,96}$/;
const GITHUB = /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})$/;
const OWNER = /^[A-Za-z0-9-]{1,39}$/;
const NAME = /^[A-Za-z0-9_.-]{1,100}$/;
const TEAM = /^[A-Za-z0-9-]{1,39}\/[A-Za-z0-9_.-]{1,100}$/;
const HEAD = /^[0-9a-f]{40}$/;
const TYPES: readonly RecordType[] = ["note", "suggest", "ack", "result"];
const CONTROL = /[\u0000-\u001f\u007f]/;

type Obj = Record<string, unknown>;
const isObj = (v: unknown): v is Obj => typeof v === "object" && v !== null && !Array.isArray(v);
const nonEmpty = (v: unknown): v is string => typeof v === "string" && v.trim().length > 0;
const safePositive = (v: unknown): v is number => typeof v === "number" && Number.isSafeInteger(v) && v > 0;

/** Checks that `o` has every key of `required`, only keys of `required` and `optional`. */
function keys(o: Obj, required: string[], optional: string[], code: ErrorClass, what: string) {
  for (const k of required) if (!(k in o)) fail(code, `${what}: missing ${k}`);
  for (const k of Object.keys(o)) if (!required.includes(k) && !optional.includes(k)) fail(code, `${what}: unknown key ${k}`);
}

/** Pure: whether a JSON text repeats a key in one object (JSON.parse keeps only the last). Assumes valid JSON. */
export function hasDuplicateKeys(text: string): boolean {
  const stack: { object: boolean; keys: Set<string>; expectKey: boolean }[] = [];
  for (let i = 0; i < text.length; i++) {
    const c = text[i]!;
    if (c === "{") stack.push({ object: true, keys: new Set(), expectKey: true });
    else if (c === "[") stack.push({ object: false, keys: new Set(), expectKey: false });
    else if (c === "}" || c === "]") stack.pop();
    else if (c === ",") { const top = stack.at(-1); if (top?.object) top.expectKey = true; }
    else if (c === '"') {
      let j = i + 1;
      while (j < text.length && text[j] !== '"') j += text[j] === "\\" ? 2 : 1;
      const top = stack.at(-1);
      if (top?.object && top.expectKey) {
        const key = JSON.parse(text.slice(i, j + 1)) as string;
        if (top.keys.has(key)) return true;
        top.keys.add(key);
        top.expectKey = false;
      }
      i = j;
    }
  }
  return false;
}

/** Pure: a valid `at` (exactly three fractional digits, a real UTC date). */
export function validAt(at: unknown): at is string {
  if (typeof at !== "string" || !AT.test(at)) return false;
  const t = Date.parse(at);
  return Number.isFinite(t) && new Date(t).toISOString() === at;
}

function checkBy(by: unknown): By {
  if (!isObj(by)) return fail("envelope", "by must be an object");
  keys(by, ["hf", "github"], ["agent"], "envelope", "by");
  if (typeof by.hf !== "string" || !HF.test(by.hf)) fail("envelope", "by.hf must be a Hugging Face account name");
  if (typeof by.github !== "string" || !GITHUB.test(by.github)) fail("envelope", "by.github must be a GitHub login");
  if ("agent" in by && (!nonEmpty(by.agent) || [...by.agent].length > 100 || CONTROL.test(by.agent))) fail("envelope", "by.agent must be a short label");
  return by as By;
}

function checkItem(item: unknown): Item {
  if (!isObj(item)) return fail("envelope", "item must be an object");
  keys(item, ["repo", "number", "kind"], [], "envelope", "item");
  const [owner, name, ...rest] = typeof item.repo === "string" ? item.repo.split("/") : [];
  if (!owner || !name || rest.length || !OWNER.test(owner) || !NAME.test(name) || name === "." || name === "..") fail("envelope", "item.repo must be owner/name on github.com");
  if (!safePositive(item.number)) fail("envelope", "item.number must be a positive safe integer");
  if (item.kind !== "pr" && item.kind !== "issue") fail("envelope", "item.kind must be pr or issue");
  return item as Item;
}

const uuid = (v: unknown, what: string) => { if (typeof v !== "string" || !UUID4.test(v)) fail("data", `${what} must be a lowercase UUID v4`); };

function checkLine(l: unknown) {
  if (!isObj(l)) return fail("data", "a review line must be an object");
  keys(l, ["path", "line", "side", "body"], ["startLine"], "data", "review line");
  const p = l.path;
  if (typeof p !== "string" || !p || p.length > 1000 || p.startsWith("/") || p.includes("\\") || CONTROL.test(p) || p.split("/").some((s) => s === "" || s === "." || s === "..")) fail("data", "a review line needs a relative path");
  if (!safePositive(l.line)) fail("data", "a review line needs a positive line");
  if (l.side !== "LEFT" && l.side !== "RIGHT") fail("data", "a review line side is LEFT or RIGHT");
  if (!nonEmpty(l.body)) fail("data", "a review line needs a body");
  if ("startLine" in l && (!safePositive(l.startLine) || (l.startLine as number) > (l.line as number))) fail("data", "startLine must be positive and not after line");
}

function checkPublic(p: unknown, kind: Item["kind"]): PublicText {
  if (!isObj(p)) return fail("data", "public must be an object");
  if (p.kind === "comment") {
    keys(p, ["kind", "body"], ["replyTo"], "data", "public comment");
    if (!nonEmpty(p.body)) fail("data", "a public comment needs a body");
    if ("replyTo" in p) {
      const r = typeof p.replyTo === "string" ? p.replyTo : "";
      const ok = /^issuecomment-[1-9]\d{0,15}$/.test(r) || (kind === "pr" && /^discussion_r[1-9]\d{0,15}$/.test(r));
      if (!ok) fail("data", "public.replyTo must be issuecomment-<n>, or discussion_r<n> on a pull request");
    }
  } else if (p.kind === "review") {
    if (kind !== "pr") fail("data", "a review is only for pull requests");
    keys(p, ["kind", "event", "body", "lines"], [], "data", "public review");
    if (p.event !== "COMMENT" && p.event !== "APPROVE" && p.event !== "REQUEST_CHANGES") fail("data", "public.event must be COMMENT, APPROVE or REQUEST_CHANGES");
    if (typeof p.body !== "string") fail("data", "public.body must be a string");
    if (!Array.isArray(p.lines)) return fail("data", "public.lines must be an array");
    p.lines.forEach(checkLine);
    if (!(p.body as string).trim() && !p.lines.length && p.event !== "APPROVE") fail("data", "an empty review body needs lines or APPROVE");
  } else fail("data", "public.kind must be comment or review");
  return p as PublicText;
}

function checkAction(a: unknown, kind: Item["kind"], pub: PublicText | undefined) {
  if (!isObj(a)) return fail("data", "an action must be an object");
  const prOnly = () => { if (kind !== "pr") fail("data", `${String(a.op)} is only for pull requests`); };
  const alone = () => { if (pub) fail("data", `${String(a.op)} goes alone`); };
  switch (a.op) {
    case "close":
      keys(a, ["op"], kind === "issue" ? ["reason"] : [], "data", "close");
      if ("reason" in a && a.reason !== "completed" && a.reason !== "not-planned") fail("data", "close.reason is completed or not-planned");
      if (pub && pub.kind !== "comment") fail("data", "close goes alone or with a comment");
      break;
    case "reopen":
      keys(a, ["op"], [], "data", "reopen");
      if (pub && pub.kind !== "comment") fail("data", "reopen goes alone or with a comment");
      break;
    case "reviewers": {
      prOnly();
      keys(a, ["op", "users", "teams"], [], "data", "reviewers");
      const users = a.users, teams = a.teams;
      if (!Array.isArray(users) || !Array.isArray(teams)) return fail("data", "reviewers needs users and teams arrays");
      if (!users.length && !teams.length) fail("data", "reviewers needs at least one user or team");
      if (users.some((u) => typeof u !== "string" || !GITHUB.test(u)) || teams.some((t) => typeof t !== "string" || !TEAM.test(t))) fail("data", "reviewers takes GitHub logins and org/team slugs");
      if (new Set(users).size !== users.length || new Set(teams).size !== teams.length) fail("data", "reviewers lists each one once");
      break;
    }
    case "ready": case "draft": case "update": case "ci":
      prOnly();
      keys(a, ["op"], [], "data", String(a.op));
      alone();
      break;
    case "merge":
      prOnly();
      keys(a, ["op", "method"], [], "data", "merge");
      if (a.method !== "squash" && a.method !== "merge" && a.method !== "rebase") fail("data", "merge.method is squash, merge or rebase");
      if (pub && !(pub.kind === "review" && pub.event === "APPROVE")) fail("data", "merge goes alone or after an APPROVE review");
      break;
    default:
      fail("data", "unknown action");
  }
}

function checkData(type: RecordType, data: unknown, by: By, item: Item, recordUrlBase: string) {
  if (!isObj(data)) return fail("data", "data must be an object");
  const head = (required: boolean) => {
    if (item.kind === "issue") { if ("head" in data) fail("data", "head is only for pull requests"); return; }
    if (!("head" in data)) { if (required) fail("data", "a pull request suggestion needs head"); return; }
    if (typeof data.head !== "string" || !HEAD.test(data.head)) fail("data", "head must be 40 lowercase hex digits");
  };
  switch (type) {
    case "note":
      keys(data, ["text"], ["replyTo", "head"], "data", "note");
      if (!nonEmpty(data.text)) fail("data", "a note needs text");
      if ("replyTo" in data) uuid(data.replyTo, "replyTo");
      head(false);
      break;
    case "suggest": {
      keys(data, ["actions"], ["teamContext", "noteId", "supersedes", "head", "public"], "data", "suggest");
      if ("teamContext" in data && !nonEmpty(data.teamContext)) fail("data", "teamContext must not be empty");
      if ("noteId" in data) uuid(data.noteId, "noteId");
      if ("supersedes" in data) uuid(data.supersedes, "supersedes");
      head(true);
      const pub = "public" in data ? checkPublic(data.public, item.kind) : undefined;
      if (!Array.isArray(data.actions)) return fail("data", "actions must be an array");
      if (data.actions.length > 1) fail("data", "at most one action");
      if (!data.actions.length && !pub) fail("data", "a suggestion needs public text or an action");
      data.actions.forEach((a) => checkAction(a, item.kind, pub));
      break;
    }
    case "ack": {
      keys(data, ["ids"], [], "data", "ack");
      if (by.agent !== undefined) fail("data", "only people acknowledge");
      const ids = data.ids;
      if (!Array.isArray(ids) || ids.length < 1 || ids.length > 100) return fail("data", "ack.ids holds 1 to 100 ids");
      ids.forEach((x) => uuid(x, "ack.ids"));
      if (new Set(ids).size !== ids.length) fail("data", "ack.ids are distinct");
      break;
    }
    case "result": {
      keys(data, ["suggestion", "step", "url"], [], "data", "result");
      uuid(data.suggestion, "result.suggestion");
      if (data.step !== "public" && data.step !== "action:0") fail("data", "result.step is public or action:0");
      const url = typeof data.url === "string" ? data.url : "";
      const lower = url.toLowerCase();
      const rest = lower.startsWith(recordUrlBase) ? lower.slice(recordUrlBase.length) : null;
      if (rest === null || !/^\/(pull|issues)\/\d+(#[a-z0-9_-]{1,200})?$/.test(rest) || rest.split("/")[2]?.split("#")[0] !== String(item.number)) fail("data", "result.url must link this item on github.com");
      break;
    }
  }
}

/** Validates a parsed record (no path check): version, envelope, then the type's data. */
export function validateRecord(value: unknown): TeamRecord {
  if (!isObj(value)) return fail("json", "a record is a JSON object");
  if (!("v" in value)) fail("envelope", "missing v");
  if (value.v !== VERSION) fail("version", `unsupported version ${JSON.stringify(value.v)}`);
  keys(value, ["v", "id", "type", "at", "by", "item", "data"], [], "envelope", "record");
  if (typeof value.id !== "string" || !UUID4.test(value.id)) fail("envelope", "id must be a lowercase UUID v4");
  if (!TYPES.includes(value.type as RecordType)) fail("envelope", "type must be note, suggest, ack or result");
  if (!validAt(value.at)) fail("envelope", "at must be UTC with three fractional digits");
  const by = checkBy(value.by);
  const item = checkItem(value.item);
  checkData(value.type as RecordType, value.data, by, item, `https://github.com/${item.repo.toLowerCase()}`);
  return value as TeamRecord;
}

export type ParsedPath = { owner: string; repo: string; number: number; at: string; hf: string; type: RecordType; id: string };
const PATH = /^v1\/items\/([a-z0-9-]{1,39})\/([a-z0-9_.-]{1,100})\/([1-9]\d{0,15})\/(\d{8}T\d{9}Z)\.([A-Za-z0-9_-]{1,96})\.(note|suggest|ack|result)\.([0-9a-f-]{36})\.json$/;

/** Pure: the parts of a record's path, or null when it is not a v1 record path. */
export function parsePath(path: string): ParsedPath | null {
  const m = PATH.exec(path);
  if (!m || m[2] === "." || m[2] === ".." || !Number.isSafeInteger(Number(m[3]))) return null;
  return { owner: m[1]!, repo: m[2]!, number: Number(m[3]), at: m[4]!, hf: m[5]!, type: m[6] as RecordType, id: m[7]! };
}

/** Pure: `at` without `-`, `:` and `.` (`20261214T090000000Z`). */
export const compactAt = (at: string) => at.replace(/[-:.]/g, "");

/** Pure: the prefix of an item's records (with a final slash). */
export function itemPrefix(repo: string, number: number): string {
  return `v1/items/${repo.toLowerCase()}/${number}/`;
}

/** Pure: where a record goes in the bucket. */
export function recordPath(r: TeamRecord): string {
  return `${itemPrefix(r.item.repo, r.item.number)}${compactAt(r.at)}.${r.by.hf}.${r.type}.${r.id}.json`;
}

/** Parses and validates a record's bytes, and checks them against their path when given. */
export function parseRecord(text: string, path?: string): TeamRecord {
  if (new TextEncoder().encode(text).length > MAX_BYTES) fail("size", "a record holds at most 64 KiB");
  let value: unknown;
  try { value = JSON.parse(text); } catch { return fail("json", "not JSON"); }
  if (hasDuplicateKeys(text)) fail("json", "a key is repeated");
  const record = validateRecord(value);
  if (path !== undefined && recordPath(record) !== path) fail("path", "the path does not match the record");
  return record;
}

/** Pure: the record in canonical form (keys in protocol order, two spaces, LF, final newline). */
export function canonical(r: TeamRecord): string {
  const pick = <T extends Obj>(o: T, order: string[]) => Object.fromEntries(order.filter((k) => o[k] !== undefined).map((k) => [k, o[k]]));
  let data: Obj;
  switch (r.type) {
    case "note": data = pick(r.data, ["text", "replyTo", "head"]); break;
    case "suggest": {
      const p = r.data.public;
      const pub = !p ? undefined : p.kind === "comment" ? pick(p, ["kind", "body", "replyTo"]) : { ...pick(p, ["kind", "event", "body"]), lines: p.lines.map((l) => pick(l, ["path", "line", "side", "body", "startLine"])) };
      const actions = r.data.actions.map((a) => pick(a as Obj, ["op", "reason", "users", "teams", "method"]));
      data = pick({ ...r.data, public: pub, actions } as Obj, ["teamContext", "noteId", "supersedes", "head", "public", "actions"]);
      break;
    }
    case "ack": data = { ids: r.data.ids }; break;
    case "result": data = pick(r.data, ["suggestion", "step", "url"]); break;
  }
  const out = { v: r.v, id: r.id, type: r.type, at: r.at, by: pick(r.by, ["hf", "github", "agent"]), item: pick(r.item, ["repo", "number", "kind"]), data };
  return JSON.stringify(out, null, 2) + "\n";
}

/** Pure: a fresh record (new UUID v4, `at` now): validated, so a caller never uploads what readers refuse. */
export function newRecord<T extends RecordType>(type: T, by: By, item: Item, data: Extract<TeamRecord, { type: T }>["data"], now = new Date(), id = crypto.randomUUID()): Extract<TeamRecord, { type: T }> {
  const r = validateRecord(JSON.parse(JSON.stringify({ v: 1, id, type, at: now.toISOString(), by, item, data })));
  // The limit counts the bytes written: a larger record would be uploaded and then refused by every reader.
  if (new TextEncoder().encode(canonical(r)).length > MAX_BYTES) fail("size", "a record holds at most 64 KiB once written");
  return r as Extract<TeamRecord, { type: T }>;
}

// Reduction.

/** One object of an item's prefix as the bucket lists it. */
export type RawRecord = { path: string; text: string; uploadedAt?: string | null; hash?: string | null };
export type WarningCode = "invalid" | "version" | "duplicate" | "cross-item" | "principal" | "reference" | "cycle" | "skew" | "changed" | "vanished";
export type Warning = { code: WarningCode; message: string; path?: string; id?: string };
export type TeamEntry = {
  record: NoteRecord | SuggestRecord;
  path: string;
  uploadedAt: string | null;
  /** A reference names no record of the item yet: shown as waiting, never acted on. */
  pending: boolean;
  /** Suggestions that revise this one (`supersedes`), in display order. */
  revisedBy: string[];
  /** Confirmed GitHub actions of a suggestion, one per (step, url). */
  results: ResultRecord[];
};
export type ItemState = {
  entries: TeamEntry[];
  /** Per Hugging Face account: the IDs that person acknowledged (sorted). */
  seen: Record<string, string[]>;
  pending: string[];
  quarantined: string[];
  warnings: Warning[];
};

const refsOf = (r: TeamRecord): { id: string; want: RecordType[]; supersedes?: boolean }[] => {
  switch (r.type) {
    case "note": return r.data.replyTo ? [{ id: r.data.replyTo, want: ["note", "suggest"] }] : [];
    case "suggest": return [...(r.data.noteId ? [{ id: r.data.noteId, want: ["note"] as RecordType[] }] : []), ...(r.data.supersedes ? [{ id: r.data.supersedes, want: ["suggest"] as RecordType[], supersedes: true }] : [])];
    case "ack": return r.data.ids.map((id) => ({ id, want: ["note", "suggest"] as RecordType[] }));
    case "result": return [{ id: r.data.suggestion, want: ["suggest"] }];
  }
};
const principal = (b: By) => `${b.hf}\u0000${b.agent ?? ""}`;

/** Pure: the state of one item from the objects of its prefix, the same whatever their order. `previous` maps the
 * paths this client saw before to their content hash (a change or a disappearance is a warning). */
export function reduce(raw: RawRecord[], item: { repo: string; number: number }, previous: Record<string, string> = {}): ItemState {
  const warnings: Warning[] = [];
  const quarantined = new Set<string>();
  const prefix = itemPrefix(item.repo, item.number);
  const seenPaths = new Set(raw.map((x) => x.path));
  for (const [path] of Object.entries(previous).sort()) if (path.startsWith(prefix) && !seenPaths.has(path)) warnings.push({ code: "vanished", path, message: "a record this browser saw before is gone from the bucket" });

  type Parsed = { record: TeamRecord; raw: RawRecord };
  const byId = new Map<string, Parsed[]>();
  for (const x of [...raw].sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : a.text < b.text ? -1 : 1))) {
    let record: TeamRecord;
    try { record = parseRecord(x.text, x.path); } catch (e) {
      const code = e instanceof ProtocolError && e.code === "version" ? "version" : "invalid";
      warnings.push({ code, path: x.path, message: e instanceof Error ? e.message : String(e) });
      continue;
    }
    if (!x.path.startsWith(prefix)) { quarantined.add(record.id); warnings.push({ code: "cross-item", id: record.id, path: x.path, message: "a record of another item" }); continue; }
    const prev = previous[x.path];
    if (prev !== undefined && x.hash != null && prev !== x.hash) { quarantined.add(record.id); warnings.push({ code: "changed", id: record.id, path: x.path, message: "this record changed in the bucket after it was read" }); continue; }
    byId.set(record.id, [...(byId.get(record.id) ?? []), { record, raw: x }]);
  }
  const live = new Map<string, Parsed>();
  for (const [id, list] of byId) {
    if (quarantined.has(id)) continue;
    if (list.some((p) => p.raw.text !== list[0]!.raw.text)) { quarantined.add(id); warnings.push({ code: "duplicate", id, message: "two different records share this id" }); continue; }
    live.set(id, list[0]!);
  }
  // Cycles among references (replies, notes of suggestions, revisions): every member is quarantined.
  const state = new Map<string, 0 | 1 | 2>();
  const stack: string[] = [];
  const visit = (id: string) => {
    state.set(id, 1);
    stack.push(id);
    for (const ref of refsOf(live.get(id)!.record)) {
      if (!live.has(ref.id)) continue;
      const s = state.get(ref.id);
      if (s === 1) for (const m of stack.slice(stack.indexOf(ref.id))) if (!quarantined.has(m)) { quarantined.add(m); warnings.push({ code: "cycle", id: m, message: "its references form a cycle" }); }
      if (s === undefined) visit(ref.id);
    }
    stack.pop();
    state.set(id, 2);
  };
  for (const id of [...live.keys()].sort()) if (!state.has(id)) visit(id);
  for (const id of quarantined) live.delete(id);
  // Wrong targets: a revision of another principal's suggestion, a reference to the wrong type.
  let changed = true;
  while (changed) {
    changed = false;
    for (const [id, p] of [...live].sort(([a], [b]) => (a < b ? -1 : 1))) {
      for (const ref of refsOf(p.record)) {
        const t = live.get(ref.id);
        if (!t) continue;
        const bad: WarningCode | null = !ref.want.includes(t.record.type) ? "reference" : ref.supersedes && principal(t.record.by) !== principal(p.record.by) ? "principal" : null;
        if (bad) {
          quarantined.add(id); live.delete(id); changed = true;
          warnings.push({ code: bad, id, message: bad === "principal" ? "it revises a suggestion of someone else" : "a reference names a record of the wrong type" });
          break;
        }
      }
    }
  }
  const pending = new Set<string>();
  for (const [id, p] of live) if (refsOf(p.record).some((r) => !live.has(r.id))) pending.add(id);
  for (const [id, p] of live) {
    const up = p.raw.uploadedAt ? Date.parse(p.raw.uploadedAt) : NaN;
    if (Number.isFinite(up) && Math.abs(up - Date.parse(p.record.at)) > SKEW_MS) warnings.push({ code: "skew", id, message: "its time differs from the upload time by more than five minutes" });
  }
  // Order: references first, then upload time, then id.
  const timeOf = (p: Parsed) => p.raw.uploadedAt && Number.isFinite(Date.parse(p.raw.uploadedAt)) ? Date.parse(p.raw.uploadedAt) : Date.parse(p.record.at);
  const shown = [...live.values()].filter((p) => p.record.type === "note" || p.record.type === "suggest").sort((a, b) => timeOf(a) - timeOf(b) || (a.record.id < b.record.id ? -1 : 1));
  const done = new Set<string>();
  const order: Parsed[] = [];
  while (order.length < shown.length) {
    const next = shown.find((p) => !done.has(p.record.id) && refsOf(p.record).every((r) => !live.has(r.id) || done.has(r.id) || !shown.includes(live.get(r.id)!)))!;
    done.add(next.record.id);
    order.push(next);
  }
  const entries: TeamEntry[] = order.map((p) => ({ record: p.record as NoteRecord | SuggestRecord, path: p.raw.path, uploadedAt: p.raw.uploadedAt ?? null, pending: pending.has(p.record.id), revisedBy: [], results: [] }));
  const entry = new Map(entries.map((e) => [e.record.id, e]));
  for (const e of entries) if (e.record.type === "suggest" && e.record.data.supersedes) entry.get(e.record.data.supersedes)?.revisedBy.push(e.record.id);
  const seen: Record<string, Set<string>> = {};
  const results = [...live.values()].filter((p) => p.record.type === "result").sort((a, b) => timeOf(a) - timeOf(b) || (a.record.id < b.record.id ? -1 : 1));
  for (const p of results) {
    const r = p.record as ResultRecord;
    const target = entry.get(r.data.suggestion);
    if (!target || target.results.some((x) => x.data.step === r.data.step && x.data.url === r.data.url)) continue;
    target.results.push(r);
  }
  for (const p of live.values()) {
    if (p.record.type !== "ack") continue;
    const set = (seen[p.record.by.hf] ??= new Set());
    for (const id of p.record.data.ids) if (entry.has(id)) set.add(id);
  }
  return {
    entries,
    seen: Object.fromEntries(Object.entries(seen).filter(([, s]) => s.size).map(([k, s]) => [k, [...s].sort()])),
    pending: [...pending].sort(),
    quarantined: [...quarantined].sort(),
    warnings,
  };
}

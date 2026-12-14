import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { canonical, hasDuplicateKeys, newRecord, parsePath, parseRecord, ProtocolError, recordPath, reduce, type RawRecord } from "../src/team/protocol.ts";

const dir = new URL("../../protocol/team-notes/v1/fixtures/", import.meta.url);
const load = <T>(name: string): T => JSON.parse(readFileSync(new URL(name, dir), "utf8")) as T;

test("every valid fixture parses against its path and stays canonical", () => {
  for (const f of load<{ name: string; path: string; text: string }[]>("valid.json")) {
    const r = parseRecord(f.text, f.path);
    assert.equal(canonical(r), f.text, f.name);
    assert.equal(recordPath(r), f.path, f.name);
    assert.ok(parsePath(f.path), f.name);
  }
});

test("every invalid fixture is refused with its error class", () => {
  for (const f of load<{ name: string; path: string; text: string; error: string }[]>("invalid.json")) {
    assert.throws(() => parseRecord(f.text, f.path), (e: unknown) => e instanceof ProtocolError && e.code === f.error || assert.fail(`${f.name}: ${e instanceof ProtocolError ? `${e.code} (${e.message})` : String(e)}`));
  }
});

type Scenario = { name: string; item: { repo: string; number: number }; records: RawRecord[]; previous?: Record<string, string>; expect: { order: string[]; pending: string[]; quarantined: string[]; seen: Record<string, string[]>; revisedBy: Record<string, string[]>; results: Record<string, { step: string; url: string }[]>; warnings: string[] } };

function summary(s: ReturnType<typeof reduce>) {
  return {
    order: s.entries.map((e) => e.record.id),
    pending: s.pending,
    quarantined: s.quarantined,
    seen: s.seen,
    revisedBy: Object.fromEntries(s.entries.filter((e) => e.revisedBy.length).map((e) => [e.record.id, e.revisedBy])),
    results: Object.fromEntries(s.entries.filter((e) => e.results.length).map((e) => [e.record.id, e.results.map((r) => ({ step: r.data.step, url: r.data.url }))])),
    warnings: s.warnings.map((w) => w.code).sort(),
  };
}

/** A deterministic shuffle (mulberry32). */
function shuffled<T>(list: T[], seed: number): T[] {
  const out = [...list];
  let a = seed;
  const rand = () => { a |= 0; a = (a + 0x6d2b79f5) | 0; let t = Math.imul(a ^ (a >>> 15), 1 | a); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
  for (let i = out.length - 1; i > 0; i--) { const j = Math.floor(rand() * (i + 1)); [out[i], out[j]] = [out[j]!, out[i]!]; }
  return out;
}

test("reductions reach the same state in any order", () => {
  for (const s of load<Scenario[]>("reduce.json")) {
    for (let seed = 0; seed < 20; seed++) assert.deepEqual(summary(reduce(shuffled(s.records, seed), s.item, s.previous)), s.expect, `${s.name} (order ${seed})`);
  }
});

test("duplicate keys are found at any depth, not inside strings", () => {
  assert.equal(hasDuplicateKeys('{"a": 1, "b": {"a": 2}}'), false);
  assert.equal(hasDuplicateKeys('{"a": "\\"a\\": 1", "b": [{"c": 1}, {"c": 2}]}'), false);
  assert.equal(hasDuplicateKeys('{"a": 1, "b": {"c": 2, "c": 3}}'), true);
  assert.equal(hasDuplicateKeys('{"\\u0061": 1, "a": 2}'), true);
});

test("new records are valid, canonical and placed by their path", () => {
  const r = newRecord("note", { hf: "alice", github: "alice" }, { repo: "Example-Org/Repo", number: 3, kind: "issue" }, { text: "Hello" }, new Date("2026-12-14T09:00:00Z"), "11111111-1111-4111-8111-111111111111");
  assert.equal(recordPath(r), "v1/items/example-org/repo/3/20261214T090000000Z.alice.note.11111111-1111-4111-8111-111111111111.json");
  assert.deepEqual(parseRecord(canonical(r), recordPath(r)), r);
  assert.throws(() => newRecord("note", { hf: "alice", github: "alice" }, { repo: "o/r", number: 3, kind: "issue" }, { text: "" }), ProtocolError);
});

test("a new record over 64 KiB once written is refused before any upload", () => {
  const by = { hf: "alice", github: "alice" };
  const item = { repo: "o/r", number: 1, kind: "issue" as const };
  assert.ok(newRecord("note", by, item, { text: "x".repeat(60_000) }));
  // Three bytes per character: under the limit as characters, over it as bytes.
  assert.throws(() => newRecord("note", by, item, { text: "€".repeat(30_000) }), (e: unknown) => e instanceof ProtocolError && e.code === "size");
});

test("whole numbers with a fraction read like on Home, and labels count characters", () => {
  const f = load<{ path: string; text: string }[]>("valid.json")[0]!;
  const r = parseRecord(f.text, f.path);
  assert.deepEqual(parseRecord(f.text.replace('"v": 1,', '"v": 1.0,').replace(`"number": ${r.item.number}`, `"number": ${r.item.number}.0`), f.path), r);
  assert.throws(() => parseRecord(f.text.replace(`"number": ${r.item.number}`, `"number": ${r.item.number}.5`), f.path), (e: unknown) => e instanceof ProtocolError && e.code === "envelope");
  const by = { hf: "alice", github: "alice", agent: "😀".repeat(100) };
  assert.ok(newRecord("note", by, { repo: "o/r", number: 1, kind: "issue" }, { text: "x" }));
  assert.throws(() => newRecord("note", { ...by, agent: "😀".repeat(101) }, { repo: "o/r", number: 1, kind: "issue" }, { text: "x" }));
});

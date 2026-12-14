import { test } from "node:test";
import assert from "node:assert/strict";
import { Cache, MemoryStore, partition } from "../src/team/cache.ts";

// A "load" stands for the bucket requests of one item (its listing and objects): the measure is how often it runs.
function counter() {
  let n = 0;
  return { load: async () => { n++; return { entries: [n] }; }, get count() { return n; } };
}

test("a warm navigation within the TTL makes no bucket request, also after the worker restarted", async () => {
  let now = 1_000_000;
  const store = new MemoryStore();
  const key = `${partition("alice", "org/notes", "Org/Repo")}#42`;
  const c = counter();
  const a = new Cache(store, () => now);
  await a.get(key, 60_000, false, c.load);
  now += 30_000;
  await a.get(key, 60_000, false, c.load);
  // A new worker (empty memory) with the same store.
  const b = new Cache(store, () => now);
  await b.get(key, 60_000, false, c.load);
  assert.equal(c.count, 1);
  now += 31_000;
  await b.get(key, 60_000, false, c.load);
  assert.equal(c.count, 2, "expired: read again");
  await b.get(key, 60_000, true, c.load);
  assert.equal(c.count, 3, "Refresh skips the TTL");
});

test("concurrent tabs share one read", async () => {
  const c = counter();
  const cache = new Cache(new MemoryStore());
  await Promise.all([1, 2, 3, 4].map(() => cache.get("k", 60_000, false, c.load)));
  assert.equal(c.count, 1);
});

test("partitions keep accounts, buckets and repositories apart, and clearing one leaves the others", async () => {
  const c = counter();
  const cache = new Cache(new MemoryStore());
  const mine = partition("alice", "org/notes", "o/r");
  assert.notEqual(mine, partition("bob", "org/notes", "o/r"));
  assert.notEqual(mine, partition("alice", "org/other", "o/r"));
  await cache.get(`${mine}#1`, 60_000, false, c.load);
  await cache.get(`${partition("bob", "org/notes", "o/r")}#1`, 60_000, false, c.load);
  await cache.clear("alice|");
  await cache.get(`${partition("bob", "org/notes", "o/r")}#1`, 60_000, false, c.load);
  assert.equal(c.count, 2);
  await cache.get(`${mine}#1`, 60_000, false, c.load);
  assert.equal(c.count, 3);
});

test("a load that ends after a disconnect keeps nothing", async () => {
  const c = counter();
  const cache = new Cache(new MemoryStore());
  await cache.get("k", 60_000, false, c.load, () => false);
  await cache.get("k", 60_000, false, c.load);
  assert.equal(c.count, 2);
});
